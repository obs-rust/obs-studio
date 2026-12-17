//! The fake host the `wasapi_enum_devices` Tier 1 and Tier 3 tests drive:
//! every method of [`Host`] is a knob or a recording double, so a test can see
//! the order the core asks for the enumeration's steps in ([`Fake::trace`]),
//! the names and ids the callback was given ([`Fake::callbacks`]) and what
//! `devices_match()` answered.
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/wasapi_enum_devices_windows.c`) records too, so
//! the parity test compares the two traces as they are. Only calls go into
//! it: a handle field such as the device's index is not a call the C could
//! record, so neither side records it, and the strings the callback receives
//! are compared as values.

use obs_audio_monitoring::wasapi_enum_devices::Host;

/// `IMMDeviceEnumerator *`: the fake has one enumerator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Enumerator;

/// `IMMDeviceCollection *`: the fake has one collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Collection;

/// `IMMDevice *`: a device of `Fake::devices`, or the default endpoint when
/// `is_default` is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    index: usize,
    is_default: bool,
}

/// `IPropertyStore *`: the property store of the device at `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Store(usize);

/// `WCHAR *`: the id `device_id()` handed out for a device or the default
/// endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceId {
    index: usize,
    is_default: bool,
}

/// `PROPVARIANT *`: the friendly name of the device at `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name(usize);

/// One endpoint the fake collection holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    /// The friendly name, UTF-8.
    pub name: &'static str,
    /// The endpoint id, UTF-8.
    pub id: &'static str,
}

/// The fake host. Its public fields are the knobs a test turns; everything the
/// core did lands in [`Fake::trace`] and [`Fake::callbacks`].
#[derive(Debug)]
pub struct Fake {
    /// Every step the core asked for, in order. The C oracle records the same
    /// names; a callback is `"callback:<name>:<id>"`.
    pub trace: Vec<String>,
    /// The `(name, id)` pairs the callback was given.
    pub callbacks: Vec<(String, String)>,
    /// The endpoints `endpoint_count()` reports and `item()` hands out.
    pub devices: Vec<DeviceSpec>,
    /// `CoCreateInstance()` fails: `create_enumerator()` is `None`.
    pub create_fails: bool,
    /// `EnumAudioEndpoints()` fails.
    pub enum_fails: bool,
    /// `GetCount()` fails.
    pub count_fails: bool,
    /// `Item(index)` fails for the devices whose entry is true.
    pub item_fails: Vec<bool>,
    /// `GetId()` fails for the devices whose entry is true.
    pub get_id_fails: Vec<bool>,
    /// `OpenPropertyStore()` fails for the devices whose entry is true.
    pub open_store_fails: Vec<bool>,
    /// `GetValue()` fails for the devices whose entry is true.
    pub get_value_fails: Vec<bool>,
    /// What the callback returns: `true` keeps walking, `false` stops.
    pub callback_continue: bool,
    /// The default endpoint's id, what `id_text()` returns for it.
    pub default_id: &'static str,
    /// `GetDefaultAudioEndpoint()` fails.
    pub default_endpoint_fails: bool,
    /// The default endpoint's `GetId()` fails.
    pub default_get_id_fails: bool,
}

impl Default for Fake {
    /// The world the C oracle's default host runs in: two active render
    /// endpoints, every call succeeds, the callback keeps walking and the
    /// default endpoint's id is the first device's.
    fn default() -> Self {
        Self {
            trace: Vec::new(),
            callbacks: Vec::new(),
            devices: vec![
                DeviceSpec {
                    name: "Speakers",
                    id: "id-0",
                },
                DeviceSpec {
                    name: "Headphones",
                    id: "id-1",
                },
            ],
            create_fails: false,
            enum_fails: false,
            count_fails: false,
            item_fails: vec![false; 2],
            get_id_fails: vec![false; 2],
            open_store_fails: vec![false; 2],
            get_value_fails: vec![false; 2],
            callback_continue: true,
            default_id: "id-0",
            default_endpoint_fails: false,
            default_get_id_fails: false,
        }
    }
}

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    fn record(&mut self, event: &str) {
        self.trace.push(event.to_owned());
    }

    /// Whether the `index`th entry of `knobs` is set; a missing entry is
    /// false, and so is an index past the devices.
    fn fails(&self, knobs: &[bool], index: usize) -> bool {
        knobs.get(index).copied().unwrap_or(false)
    }
}

impl Host for Fake {
    type Enumerator = Enumerator;
    type Collection = Collection;
    type Device = Device;
    type Store = Store;
    type DeviceId = DeviceId;
    type Name = Name;

    fn create_enumerator(&mut self) -> Option<Enumerator> {
        self.record("create_enumerator");
        if self.create_fails {
            None
        } else {
            Some(Enumerator)
        }
    }

    fn enum_audio_endpoints(&mut self, _enumerator: Enumerator) -> Option<Collection> {
        self.record("enum_endpoints");
        if self.enum_fails {
            None
        } else {
            Some(Collection)
        }
    }

    fn endpoint_count(&mut self, _collection: Collection) -> Option<u32> {
        self.record("endpoint_count");
        if self.count_fails {
            None
        } else {
            Some(self.devices.len() as u32)
        }
    }

    fn item(&mut self, _collection: Collection, index: u32) -> Option<Device> {
        self.record("item");
        let index = index as usize;
        if self.fails(&self.item_fails, index) {
            None
        } else {
            Some(Device {
                index,
                is_default: false,
            })
        }
    }

    fn device_id(&mut self, device: Device) -> Option<DeviceId> {
        self.record("device_id");
        if device.is_default {
            if self.default_get_id_fails {
                None
            } else {
                Some(DeviceId {
                    index: device.index,
                    is_default: true,
                })
            }
        } else if self.fails(&self.get_id_fails, device.index) {
            None
        } else {
            Some(DeviceId {
                index: device.index,
                is_default: false,
            })
        }
    }

    fn open_property_store(&mut self, device: Device) -> Option<Store> {
        self.record("open_property_store");
        if self.fails(&self.open_store_fails, device.index) {
            None
        } else {
            Some(Store(device.index))
        }
    }

    fn friendly_name(&mut self, store: Store) -> Option<Name> {
        self.record("friendly_name");
        if self.fails(&self.get_value_fails, store.0) {
            None
        } else {
            Some(Name(store.0))
        }
    }

    fn call_callback(&mut self, name: Name, id: DeviceId) -> bool {
        let device_name = self.devices[name.0].name;
        let device_id = if id.is_default {
            self.default_id
        } else {
            self.devices[id.index].id
        };
        self.record(&format!("callback:{device_name}:{device_id}"));
        self.callbacks
            .push((device_name.to_owned(), device_id.to_owned()));
        self.callback_continue
    }

    fn clear_name(&mut self, _name: Name) {
        self.record("clear_name");
    }

    fn release_store(&mut self, _store: Store) {
        self.record("release_store");
    }

    fn release_device(&mut self, _device: Device) {
        self.record("release_device");
    }

    fn free_id(&mut self, _id: DeviceId) {
        self.record("free_id");
    }

    fn release_enumerator(&mut self, _enumerator: Enumerator) {
        self.record("release_enumerator");
    }

    fn release_collection(&mut self, _collection: Collection) {
        self.record("release_collection");
    }

    fn default_endpoint(&mut self, _enumerator: Enumerator) -> Option<Device> {
        self.record("default_endpoint");
        if self.default_endpoint_fails {
            None
        } else {
            Some(Device {
                index: 0,
                is_default: true,
            })
        }
    }

    fn id_text(&mut self, id: DeviceId) -> Vec<u8> {
        if id.is_default {
            self.default_id.as_bytes().to_vec()
        } else {
            self.devices[id.index].id.as_bytes().to_vec()
        }
    }
}
