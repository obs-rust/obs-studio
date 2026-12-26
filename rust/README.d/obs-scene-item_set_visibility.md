# `obs-scene::item_set_visibility`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-set-visibility.c.h` | `obs-scene::item_set_visibility` | Swapped in hybrid `libobs`; immediate reconciliation cancels queued audio actions, decides active-child add/remove from the prior reference count, then normalizes refs and both visibility flags under the original actions mutex. Opaque private C field adapters retain atomic operations and real active-child calls. Unchanged public-API characterization covers video toggles, pending-audio removal, loaded visibility and hidden duplication; Tier 3 compares the original C body, operation order and untouched item bytes over reference/queue edges and random states, including ignored add failure. An item that left its scene meanwhile has no parent to add its source to or remove it from (#7738, an intentional difference: the C read through the NULL parent). NULL is a defensive no-op outside the defined C domain. Tier 4 does not apply. |
