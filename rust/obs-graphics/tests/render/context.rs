//! Tier 1: the graphics context lifecycle of `graphics-context.c.h` without
//! FFI. The fixture records every field operation in call order and owns the
//! flags a failed step returns, so the sequence, the error codes and the
//! reference count are asserted exactly as the C performs them.
use obs_graphics::context::{
    self, GS_ERROR_FAIL, GS_ERROR_MODULE_NOT_FOUND, GS_SUCCESS, Host, SPRITE_BUFFER_COUNT,
};
use std::collections::BTreeMap;
use std::ffi::CStr;

const TOKEN: usize = 0x1000;
const MODULE: usize = 0x3000;
const EFFECT_A: usize = 0xe1;
const EFFECT_B: usize = 0xe2;
const MODULE_NAME: &str = "libobs-d3d11.dll";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    InitMutexValues(usize),
    OpenModule(usize, &'static str),
    LoadImports(usize, &'static str),
    DeviceCreate(usize, u32),
    Store(usize),
    SetMaxTextureSize(u32),
    InitImageDeps,
    FreeImageDeps,
    InitMatrixStack(usize),
    Enter(usize),
    Leave(usize),
    InitImmediateVb(usize),
    InitSpriteVbs(usize),
    InitMutex(usize),
    InitEffectMutex(usize),
    SetBlendState(usize),
    DestroyEffect(usize),
    DestroySubregion(usize),
    DestroySprite(usize, usize),
    DestroyImmediate(usize),
    DeviceDestroy(usize),
    DestroyMutex(usize),
    DestroyEffectMutex(usize),
    FreeMatrixStack(usize),
    FreeViewportStack(usize),
    FreeBlendStateStack(usize),
    CloseModule(usize),
    Free(usize),
    CheckLockOrder,
    Lock(usize),
    Unlock(usize),
    RefInc(usize),
    RefDec(usize),
}

struct Fixture {
    context: Option<usize>,
    calls: Vec<Call>,
    logs: Vec<String>,
    /// Whether `os_dlopen`, `load_graphics_imports` and each later step
    /// succeed; `device_error` is what `device_create` returns.
    module: bool,
    imports: bool,
    device_error: i32,
    immediate_vb: bool,
    sprite_vbs: bool,
    mutex: bool,
    effect_mutex: bool,
    max_texture: u32,
    /// Live state: the device, the module, the cached effects and the
    /// per-context reference counts.
    device: bool,
    module_token: Option<usize>,
    effects: Vec<usize>,
    refs: BTreeMap<usize, i64>,
    stored: Option<usize>,
    next_graphics: usize,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            context: None,
            calls: Vec::new(),
            logs: Vec::new(),
            module: true,
            imports: true,
            device_error: GS_SUCCESS,
            immediate_vb: true,
            sprite_vbs: true,
            mutex: true,
            effect_mutex: true,
            max_texture: 8192,
            device: false,
            module_token: None,
            effects: Vec::new(),
            refs: BTreeMap::new(),
            stored: None,
            next_graphics: TOKEN,
        }
    }
}

impl Fixture {
    /// A context that reached the device, as `gs_create` leaves it.
    fn live(&mut self) -> usize {
        let graphics = context::create(self, MODULE_NAME, 0);
        assert_eq!(graphics, GS_SUCCESS);
        self.calls.clear();
        self.logs.clear();
        self.stored.expect("gs_create stored the context")
    }

    fn marks(&self) -> Vec<Call> {
        self.calls.clone()
    }

    fn drained(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }
}

impl Host for Fixture {
    type Graphics = usize;
    type Module = usize;
    type Effect = usize;
    type Name = &'static str;

    fn context(&self) -> Option<usize> {
        self.context
    }

    fn set_context(&mut self, graphics: Option<usize>) {
        self.context = graphics;
    }

    fn valid(&mut self, function: &CStr) -> bool {
        if self.context.is_none() {
            self.logs.push(format!(
                "{}: called while not in a graphics context",
                function.to_str().unwrap()
            ));
            return false;
        }
        true
    }

    fn object_valid(&mut self, object: usize, function: &CStr, name: &CStr) -> bool {
        if object == 0 {
            self.logs.push(format!(
                "{}: Null '{}' parameter",
                function.to_str().unwrap(),
                name.to_str().unwrap()
            ));
            return false;
        }
        true
    }

    fn alloc(&mut self) -> usize {
        let graphics = self.next_graphics;
        self.next_graphics += TOKEN;
        self.refs.insert(graphics, 0);
        graphics
    }

    fn free(&mut self, graphics: usize) {
        self.calls.push(Call::Free(graphics));
        self.refs.remove(&graphics);
    }

    fn init_mutex_values(&mut self, graphics: usize) {
        self.calls.push(Call::InitMutexValues(graphics));
    }

    fn open_module(&mut self, graphics: usize, module: &'static str) -> bool {
        self.calls.push(Call::OpenModule(graphics, module));
        if self.module {
            self.module_token = Some(MODULE);
        }
        self.module
    }

    fn module(&self, _graphics: usize) -> Option<usize> {
        self.module_token
    }

    fn close_module(&mut self, module: usize) {
        self.calls.push(Call::CloseModule(module));
        self.module_token = None;
    }

    fn load_imports(&mut self, graphics: usize, module: &'static str) -> bool {
        self.calls.push(Call::LoadImports(graphics, module));
        self.imports
    }

    fn device_create(&mut self, graphics: usize, adapter: u32) -> i32 {
        self.calls.push(Call::DeviceCreate(graphics, adapter));
        if self.device_error != GS_SUCCESS {
            return self.device_error;
        }
        self.device = true;
        GS_SUCCESS
    }

    fn store(&mut self, graphics: usize) {
        self.calls.push(Call::Store(graphics));
        self.stored = Some(graphics);
    }

    fn device_max_texture_size(&self, _graphics: usize) -> u32 {
        self.max_texture
    }

    fn set_image_max_texture_size(&mut self, size: u32) {
        self.calls.push(Call::SetMaxTextureSize(size));
    }

    fn init_image_deps(&mut self) {
        self.calls.push(Call::InitImageDeps);
    }

    fn free_image_deps(&mut self) {
        self.calls.push(Call::FreeImageDeps);
    }

    fn init_matrix_stack(&mut self, graphics: usize) {
        self.calls.push(Call::InitMatrixStack(graphics));
    }

    fn device_enter_context(&mut self, graphics: usize) {
        self.calls.push(Call::Enter(graphics));
    }

    fn device_leave_context(&mut self, graphics: usize) {
        self.calls.push(Call::Leave(graphics));
    }

    fn init_immediate_vb(&mut self, graphics: usize) -> bool {
        self.calls.push(Call::InitImmediateVb(graphics));
        self.immediate_vb
    }

    fn init_sprite_vbs(&mut self, graphics: usize) -> bool {
        self.calls.push(Call::InitSpriteVbs(graphics));
        self.sprite_vbs
    }

    fn init_mutex(&mut self, graphics: usize) -> bool {
        self.calls.push(Call::InitMutex(graphics));
        self.mutex
    }

    fn init_effect_mutex(&mut self, graphics: usize) -> bool {
        self.calls.push(Call::InitEffectMutex(graphics));
        self.effect_mutex
    }

    fn set_blend_state(&mut self, graphics: usize) {
        self.calls.push(Call::SetBlendState(graphics));
    }

    fn has_device(&self, _graphics: usize) -> bool {
        self.device
    }

    fn first_effect(&self, _graphics: usize) -> Option<usize> {
        self.effects.first().copied()
    }

    fn next_effect(&self, effect: usize) -> Option<usize> {
        let position = self.effects.iter().position(|&e| e == effect)?;
        self.effects.get(position + 1).copied()
    }

    fn destroy_effect(&mut self, effect: usize) {
        self.calls.push(Call::DestroyEffect(effect));
    }

    fn destroy_subregion(&mut self, graphics: usize) {
        self.calls.push(Call::DestroySubregion(graphics));
    }

    fn destroy_sprite(&mut self, graphics: usize, index: usize) {
        self.calls.push(Call::DestroySprite(graphics, index));
    }

    fn destroy_immediate(&mut self, graphics: usize) {
        self.calls.push(Call::DestroyImmediate(graphics));
    }

    fn device_destroy(&mut self, graphics: usize) {
        self.calls.push(Call::DeviceDestroy(graphics));
        self.device = false;
    }

    fn destroy_mutex(&mut self, graphics: usize) {
        self.calls.push(Call::DestroyMutex(graphics));
    }

    fn destroy_effect_mutex(&mut self, graphics: usize) {
        self.calls.push(Call::DestroyEffectMutex(graphics));
    }

    fn free_matrix_stack(&mut self, graphics: usize) {
        self.calls.push(Call::FreeMatrixStack(graphics));
    }

    fn free_viewport_stack(&mut self, graphics: usize) {
        self.calls.push(Call::FreeViewportStack(graphics));
    }

    fn free_blend_state_stack(&mut self, graphics: usize) {
        self.calls.push(Call::FreeBlendStateStack(graphics));
    }

    fn check_lock_order(&mut self) {
        self.calls.push(Call::CheckLockOrder);
    }

    fn lock(&mut self, graphics: usize) {
        self.calls.push(Call::Lock(graphics));
    }

    fn unlock(&mut self, graphics: usize) {
        self.calls.push(Call::Unlock(graphics));
    }

    fn ref_inc(&mut self, graphics: usize) {
        self.calls.push(Call::RefInc(graphics));
        *self.refs.entry(graphics).or_insert(0) += 1;
    }

    fn ref_dec(&mut self, graphics: usize) -> i64 {
        self.calls.push(Call::RefDec(graphics));
        let refs = self.refs.entry(graphics).or_insert(0);
        *refs -= 1;
        *refs
    }
}

#[test]
fn test_gs_create_initializes_in_order() {
    let mut host = Fixture::default();
    assert_eq!(
        context::create(&mut host, MODULE_NAME, 3),
        GS_SUCCESS,
        "a complete context returns the device's success"
    );
    assert_eq!(host.stored, Some(TOKEN));
    assert_eq!(
        host.context, None,
        "graphics_init clears the thread's context"
    );
    assert_eq!(
        host.marks(),
        [
            Call::InitMutexValues(TOKEN),
            Call::OpenModule(TOKEN, MODULE_NAME),
            Call::LoadImports(TOKEN, MODULE_NAME),
            Call::DeviceCreate(TOKEN, 3),
            Call::InitMatrixStack(TOKEN),
            Call::Enter(TOKEN),
            Call::InitImmediateVb(TOKEN),
            Call::InitSpriteVbs(TOKEN),
            Call::InitMutex(TOKEN),
            Call::InitEffectMutex(TOKEN),
            Call::SetBlendState(TOKEN),
            Call::Leave(TOKEN),
            Call::InitImageDeps,
            Call::SetMaxTextureSize(8192),
            Call::Store(TOKEN),
        ]
    );
    assert!(host.logs.is_empty());
}

#[test]
fn test_gs_create_module_not_found() {
    let mut host = Fixture {
        module: false,
        ..Fixture::default()
    };
    assert_eq!(
        context::create(&mut host, MODULE_NAME, 0),
        GS_ERROR_MODULE_NOT_FOUND,
        "a failed os_dlopen is the only -2"
    );
    assert_eq!(host.stored, None);
    assert_eq!(
        host.marks(),
        [
            Call::InitMutexValues(TOKEN),
            Call::OpenModule(TOKEN, MODULE_NAME),
            Call::DestroyMutex(TOKEN),
            Call::DestroyEffectMutex(TOKEN),
            Call::FreeMatrixStack(TOKEN),
            Call::FreeViewportStack(TOKEN),
            Call::FreeBlendStateStack(TOKEN),
            Call::Free(TOKEN),
            Call::FreeImageDeps,
        ],
        "no module to close, no thread context to leave and no device"
    );
}

#[test]
fn test_gs_create_imports_failure() {
    let mut host = Fixture {
        imports: false,
        ..Fixture::default()
    };
    assert_eq!(context::create(&mut host, MODULE_NAME, 0), GS_ERROR_FAIL);
    assert_eq!(
        host.marks(),
        [
            Call::InitMutexValues(TOKEN),
            Call::OpenModule(TOKEN, MODULE_NAME),
            Call::LoadImports(TOKEN, MODULE_NAME),
            Call::DestroyMutex(TOKEN),
            Call::DestroyEffectMutex(TOKEN),
            Call::FreeMatrixStack(TOKEN),
            Call::FreeViewportStack(TOKEN),
            Call::FreeBlendStateStack(TOKEN),
            Call::CloseModule(MODULE),
            Call::Free(TOKEN),
            Call::FreeImageDeps,
        ]
    );
}

#[test]
fn test_gs_create_returns_the_device_error() {
    let mut host = Fixture {
        device_error: -3,
        ..Fixture::default()
    };
    assert_eq!(
        context::create(&mut host, MODULE_NAME, 1),
        -3,
        "a failed device_create is not replaced by -1"
    );
    assert_eq!(
        host.marks(),
        [
            Call::InitMutexValues(TOKEN),
            Call::OpenModule(TOKEN, MODULE_NAME),
            Call::LoadImports(TOKEN, MODULE_NAME),
            Call::DeviceCreate(TOKEN, 1),
            Call::DestroyMutex(TOKEN),
            Call::DestroyEffectMutex(TOKEN),
            Call::FreeMatrixStack(TOKEN),
            Call::FreeViewportStack(TOKEN),
            Call::FreeBlendStateStack(TOKEN),
            Call::CloseModule(MODULE),
            Call::Free(TOKEN),
            Call::FreeImageDeps,
        ],
        "the context never entered the device, so gs_destroy has nothing to leave"
    );
}

#[test]
fn test_gs_destroy_null_pointer() {
    let mut host = Fixture::default();
    context::destroy(&mut host, 0);
    assert_eq!(host.logs, ["gs_destroy: Null 'graphics' parameter"]);
    assert!(host.calls.is_empty());
}

#[test]
fn test_gs_destroy_without_a_device() {
    let mut host = Fixture::default();
    let graphics = host.alloc();
    host.module_token = Some(MODULE);

    context::destroy(&mut host, graphics);

    assert_eq!(
        host.marks(),
        [
            Call::DestroyMutex(graphics),
            Call::DestroyEffectMutex(graphics),
            Call::FreeMatrixStack(graphics),
            Call::FreeViewportStack(graphics),
            Call::FreeBlendStateStack(graphics),
            Call::CloseModule(MODULE),
            Call::Free(graphics),
            Call::FreeImageDeps,
        ],
        "a context whose device_create failed still frees its mutexes and module"
    );
}

#[test]
fn test_gs_destroy_leaves_then_frees_the_device_and_buffers() {
    let mut host = Fixture::default();
    let graphics = host.live();
    host.effects = vec![EFFECT_A, EFFECT_B];

    context::enter_context(&mut host, graphics);
    context::enter_context(&mut host, graphics);
    host.drained();

    context::destroy(&mut host, graphics);

    let mut expected = vec![
        // Two references, so the first leave keeps the context entered.
        Call::RefDec(graphics),
        Call::RefDec(graphics),
        Call::Leave(graphics),
        Call::Unlock(graphics),
        // The device block: effects, buffers, the device, then the limit.
        Call::Enter(graphics),
        Call::DestroyEffect(EFFECT_A),
        Call::DestroyEffect(EFFECT_B),
        Call::DestroySubregion(graphics),
    ];
    for index in (0..SPRITE_BUFFER_COUNT).rev() {
        expected.push(Call::DestroySprite(graphics, index));
    }
    expected.extend([
        Call::DestroyImmediate(graphics),
        Call::DeviceDestroy(graphics),
        Call::SetMaxTextureSize(0),
        Call::DestroyMutex(graphics),
        Call::DestroyEffectMutex(graphics),
        Call::FreeMatrixStack(graphics),
        Call::FreeViewportStack(graphics),
        Call::FreeBlendStateStack(graphics),
        Call::CloseModule(MODULE),
        Call::Free(graphics),
        Call::FreeImageDeps,
    ]);
    assert_eq!(host.marks(), expected);
    assert_eq!(host.context, None, "the freed context is not this thread's");
}

#[test]
fn test_gs_enter_context_null_pointer() {
    let mut host = Fixture::default();
    context::enter_context(&mut host, 0);
    assert_eq!(host.logs, ["gs_enter_context: Null 'graphics' parameter"]);
    assert!(host.calls.is_empty());
}

#[test]
fn test_gs_enter_and_leave_refcount() {
    let mut host = Fixture::default();
    let graphics = host.alloc();
    let other = host.alloc();

    context::enter_context(&mut host, graphics);
    assert_eq!(
        host.drained(),
        [
            Call::CheckLockOrder,
            Call::Lock(graphics),
            Call::Enter(graphics),
            Call::RefInc(graphics),
        ],
        "the first entry checks the lock order before it can wait for the mutex"
    );
    assert_eq!(context::get_context(&host), Some(graphics));

    context::enter_context(&mut host, graphics);
    assert_eq!(
        host.drained(),
        [Call::RefInc(graphics)],
        "a repeated entry waits for nothing, so it checks nothing"
    );

    context::leave_context(&mut host);
    assert_eq!(host.drained(), [Call::RefDec(graphics)]);
    assert_eq!(
        context::get_context(&host),
        Some(graphics),
        "one reference left: the device stays entered"
    );

    context::enter_context(&mut host, other);
    assert_eq!(
        host.drained(),
        [
            Call::RefDec(graphics),
            Call::Leave(graphics),
            Call::Unlock(graphics),
            Call::CheckLockOrder,
            Call::Lock(other),
            Call::Enter(other),
            Call::RefInc(other),
        ],
        "switching leaves every reference on the old context first"
    );
    assert_eq!(context::get_context(&host), Some(other));

    context::leave_context(&mut host);
    assert_eq!(
        host.drained(),
        [Call::RefDec(other), Call::Leave(other), Call::Unlock(other),],
        "the last reference leaves the device and clears the thread"
    );
    assert_eq!(context::get_context(&host), None);

    context::leave_context(&mut host);
    assert_eq!(
        host.logs,
        ["gs_leave_context: called while not in a graphics context"]
    );
    assert!(host.calls.is_empty());
}

#[test]
fn test_gs_get_context_reports_the_threads_context() {
    let mut host = Fixture::default();
    let graphics = host.alloc();
    assert_eq!(context::get_context(&host), None);

    context::enter_context(&mut host, graphics);
    assert_eq!(context::get_context(&host), Some(graphics));
    assert_eq!(
        host.drained(),
        [
            Call::CheckLockOrder,
            Call::Lock(graphics),
            Call::Enter(graphics),
            Call::RefInc(graphics),
        ],
        "get_context reads the thread's context without entering it"
    );

    context::leave_context(&mut host);
    assert_eq!(context::get_context(&host), None);
}
