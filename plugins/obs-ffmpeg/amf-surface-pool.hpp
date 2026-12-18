#pragma once

#include <cstddef>
#include <cstdint>
#include <utility>
#include <vector>

namespace obs_amf {

struct SurfaceDesc {
	uint32_t width = 0;
	uint32_t height = 0;
	uint32_t format = 0;

	bool operator==(const SurfaceDesc &other) const noexcept
	{
		return width == other.width && height == other.height && format == other.format;
	}

	bool operator!=(const SurfaceDesc &other) const noexcept { return !(*this == other); }
};

/*
 * Pool of paired (ID3D11Texture2D, AMFSurface) objects for AMD AMF DX11
 * texture encoding (#6572).
 *
 * Ownership & lifecycle invariants:
 * - Each pooled slot owns one strong reference to its texture and one strong
 *   reference to the AMFSurface wrapping that texture.
 * - A slot is idle (reusable) iff the pool holds the sole remaining reference
 *   to its AMFSurface (Traits::is_sole_owner(slot.surface) == true). For AMF
 *   interfaces, Acquire()+Release() atomically reports the exact refcount
 *   without relying on OnSurfaceDataRelease (which only fires at refcount 0).
 * - Acquire returns an RAII Lease that holds its own strong reference to the
 *   AMFSurface (and texture) for the duration of the encode call:
 *     * While the Lease is alive, refcount >= 2, preventing double-checkout.
 *     * When SubmitInput accepts the surface, AMF acquires an additional ref;
 *       destroying the Lease leaves refcount >= 2 until AMF finishes with it.
 *     * If SubmitInput throws before AMF takes a ref, destroying the Lease
 *       returns refcount to 1, immediately making the slot reusable.
 * - Reused surfaces are reset via Traits::reset_surface() (AMFSurface::Clear(),
 *   SetPts(0), SetDuration(0)) so per-frame properties (FORCE_PICTURE_TYPE,
 *   ROI_DATA, PTS) never leak across frames.
 * - Teardown and invalidation ALWAYS release every AMFSurface BEFORE its
 *   backing texture so the native texture outlives the AMFSurface wrapper.
 * - Bounded capacity: the pool retains at most max_slots entries in a
 *   pre-reserved flat vector (zero steady-state heap allocations and zero
 *   std::unordered_map churn). If a burst exceeds max_slots with every pooled
 *   slot still in flight, acquire() returns an ephemeral unpooled Lease that
 *   self-releases once the encoder finishes with it.
 * - Dimension or format changes invalidate all existing pooled slots and
 *   recreate cleanly for the new SurfaceDesc.
 */
template<typename Traits> class SurfacePool {
public:
	using TextureHandle = typename Traits::TextureHandle;
	using SurfaceHandle = typename Traits::SurfaceHandle;

	static constexpr size_t kDefaultMaxSlots = 16;

	class Lease {
	public:
		Lease() = default;

		Lease(TextureHandle &&texture, SurfaceHandle &&surface, bool reused, bool pooled) noexcept
			: reused_(reused),
			  pooled_(pooled)
		{
			Traits::move_texture(texture_, texture);
			Traits::move_surface(surface_, surface);
		}

		Lease(const Lease &) = delete;
		Lease &operator=(const Lease &) = delete;

		Lease(Lease &&other) noexcept : reused_(other.reused_), pooled_(other.pooled_)
		{
			Traits::move_texture(texture_, other.texture_);
			Traits::move_surface(surface_, other.surface_);
			other.reused_ = false;
			other.pooled_ = false;
		}

		Lease &operator=(Lease &&other) noexcept
		{
			if (this != &other) {
				release();
				Traits::move_texture(texture_, other.texture_);
				Traits::move_surface(surface_, other.surface_);
				reused_ = other.reused_;
				pooled_ = other.pooled_;
				other.reused_ = false;
				other.pooled_ = false;
			}
			return *this;
		}

		~Lease() { release(); }

		void release() noexcept
		{
			/* Always release the AMFSurface wrapper BEFORE its backing texture. */
			Traits::release_surface(surface_);
			Traits::release_texture(texture_);
		}

		TextureHandle &texture() noexcept { return texture_; }
		const TextureHandle &texture() const noexcept { return texture_; }
		SurfaceHandle &surface() noexcept { return surface_; }
		const SurfaceHandle &surface() const noexcept { return surface_; }
		bool reused() const noexcept { return reused_; }
		bool pooled() const noexcept { return pooled_; }

	private:
		TextureHandle texture_{};
		SurfaceHandle surface_{};
		bool reused_ = false;
		bool pooled_ = false;
	};

	explicit SurfacePool(size_t max_slots = kDefaultMaxSlots) : max_slots_(max_slots)
	{
		if (max_slots_ > 0) {
			slots_.reserve(max_slots_);
		}
	}

	SurfacePool(const SurfacePool &) = delete;
	SurfacePool &operator=(const SurfacePool &) = delete;

	~SurfacePool() { clear(); }

	template<typename CreateTexFn, typename CreateSurfFn>
	Lease acquire(const SurfaceDesc &desc, CreateTexFn &&create_texture, CreateSurfFn &&create_surface)
	{
		if (has_desc_ && desc_ != desc) {
			clear();
		}

		/* Round-robin probe: in FIFO encoder pipelines, cursor_ hits on probe 0. */
		const size_t count = slots_.size();
		for (size_t offset = 0; offset < count; ++offset) {
			const size_t idx = (cursor_ + offset) % count;
			Slot &slot = slots_[idx];
			if (Traits::is_sole_owner(slot.surface)) {
				cursor_ = (idx + 1) % count;
				Traits::reset_surface(slot.surface);
				TextureHandle lease_tex = Traits::clone_texture(slot.texture);
				SurfaceHandle lease_surf = Traits::clone_surface(slot.surface);
				return Lease(std::move(lease_tex), std::move(lease_surf), /*reused=*/true,
					     /*pooled=*/true);
			}
		}

		/* No idle slot available: create a new (texture, surface) pair. */
		TextureHandle tex = create_texture();
		SurfaceHandle surf = create_surface(tex);

		if (slots_.size() < max_slots_) {
			if (!has_desc_) {
				desc_ = desc;
				has_desc_ = true;
			}
			TextureHandle lease_tex = Traits::clone_texture(tex);
			SurfaceHandle lease_surf = Traits::clone_surface(surf);
			slots_.emplace_back(std::move(tex), std::move(surf));
			cursor_ = 0;
			return Lease(std::move(lease_tex), std::move(lease_surf), /*reused=*/false, /*pooled=*/true);
		}

		/* Pool is at max_slots_ and all pooled slots are busy: return an
		 * ephemeral unpooled lease so active surfaces are never overwritten
		 * and pooled VRAM remains strictly bounded. */
		return Lease(std::move(tex), std::move(surf), /*reused=*/false, /*pooled=*/false);
	}

	/* Evict idle pooled slots down to at most keep_slots (releasing AMFSurface
	 * before its backing texture). Returns the number of slots evicted. */
	size_t evict_idle(size_t keep_slots) noexcept
	{
		size_t evicted = 0;
		size_t i = 0;
		while (i < slots_.size() && slots_.size() > keep_slots) {
			if (Traits::is_sole_owner(slots_[i].surface)) {
				release_slot(slots_[i]);
				if (i + 1 < slots_.size()) {
					slots_[i] = std::move(slots_.back());
				}
				slots_.pop_back();
				++evicted;
			} else {
				++i;
			}
		}
		if (slots_.empty() || cursor_ >= slots_.size()) {
			cursor_ = 0;
		}
		return evicted;
	}

	void clear() noexcept
	{
		for (Slot &slot : slots_) {
			release_slot(slot);
		}
		slots_.clear();
		cursor_ = 0;
		has_desc_ = false;
		desc_ = SurfaceDesc{};
	}

	size_t size() const noexcept { return slots_.size(); }
	size_t capacity() const noexcept { return slots_.capacity(); }
	size_t max_slots() const noexcept { return max_slots_; }
	bool empty() const noexcept { return slots_.empty(); }
	bool has_desc() const noexcept { return has_desc_; }
	const SurfaceDesc &desc() const noexcept { return desc_; }

private:
	struct Slot {
		TextureHandle texture{};
		SurfaceHandle surface{};

		Slot() = default;
		Slot(TextureHandle &&tex, SurfaceHandle &&surf) noexcept
		{
			Traits::move_texture(texture, tex);
			Traits::move_surface(surface, surf);
		}

		Slot(const Slot &) = delete;
		Slot &operator=(const Slot &) = delete;

		Slot(Slot &&other) noexcept
		{
			Traits::move_texture(texture, other.texture);
			Traits::move_surface(surface, other.surface);
		}

		Slot &operator=(Slot &&other) noexcept
		{
			if (this != &other) {
				release_slot(*this);
				Traits::move_texture(texture, other.texture);
				Traits::move_surface(surface, other.surface);
			}
			return *this;
		}

		~Slot() { release_slot(*this); }
	};

	static void release_slot(Slot &slot) noexcept
	{
		Traits::release_surface(slot.surface);
		Traits::release_texture(slot.texture);
	}

	std::vector<Slot> slots_;
	size_t max_slots_;
	size_t cursor_ = 0;
	SurfaceDesc desc_{};
	bool has_desc_ = false;
};

} // namespace obs_amf
