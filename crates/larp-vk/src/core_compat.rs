//! Minimal `pengvin-core` compatibility types and macros for ported PengVIn modules.

pub mod config {
    use serde::{Deserialize, Serialize};
    use std::any::type_name;
    use std::sync::OnceLock;

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Choice {
        pub label: &'static str,
    }

    impl Choice {
        pub fn new<T>(_value: &T, label: &'static str) -> Self {
            Self { label }
        }
    }

    #[derive(Debug, Clone)]
    pub enum Shape {
        Text,
        Choice { options: Vec<Choice>, open: bool },
        Slider { min: f64, max: f64, step: f64 },
    }

    pub trait Setting {
        fn shape() -> Shape;
    }

    #[derive(Debug)]
    pub struct Installed<T>(OnceLock<T>);

    impl<T> Installed<T> {
        pub const fn new() -> Self {
            Self(OnceLock::new())
        }

        pub fn install(&self, value: T) {
            if self.0.set(value).is_err() {
                panic!("{} is installed once per process", type_name::<T>());
            }
        }

        pub fn get(&self) -> &T {
            self.0
                .get()
                .unwrap_or_else(|| panic!("{} is not installed", type_name::<T>()))
        }

        pub fn try_get(&self) -> Option<&T> {
            self.0.get()
        }

        pub fn get_or_install(&self, f: impl FnOnce() -> T) -> &T {
            self.0.get_or_init(f)
        }
    }

    impl<T> Default for Installed<T> {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[macro_export]
macro_rules! core_text {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl $crate::core_compat::config::Setting for $ty {
                fn shape() -> $crate::core_compat::config::Shape {
                    $crate::core_compat::config::Shape::Text
                }
            }
        )+
    };
}

#[macro_export]
macro_rules! core_choices {
    ($ty:ty { $($value:expr => $label:literal),+ $(,)? }) => {
        $crate::core_choices!(@ $ty, false, $($value => $label),+);
    };
    (open $ty:ty { $($value:expr => $label:literal),+ $(,)? }) => {
        $crate::core_choices!(@ $ty, true, $($value => $label),+);
    };
    (@ $ty:ty, $open:literal, $($value:expr => $label:literal),+) => {
        impl $crate::core_compat::config::Setting for $ty {
            fn shape() -> $crate::core_compat::config::Shape {
                let options: ::std::vec::Vec<(Self, &'static str)> = ::std::vec![$(($value, $label)),+];
                $crate::core_compat::config::Shape::Choice {
                    options: options
                        .iter()
                        .map(|(value, label)| $crate::core_compat::config::Choice::new(value, *label))
                        .collect(),
                    open: $open,
                }
            }
        }
    };
}

#[macro_export]
macro_rules! core_bounded {
    (@shape $name:ident) => {
        $crate::core_text!($name);
    };
    (@shape $name:ident, $min:literal, $max:literal, $step:literal) => {
        impl $crate::core_compat::config::Setting for $name {
            fn shape() -> $crate::core_compat::config::Shape {
                $crate::core_compat::config::Shape::Slider {
                    min: $min as f64,
                    max: $max as f64,
                    step: $step as f64,
                }
            }
        }
    };
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident($ty:ty) $(= $default:expr)?, $value:ident if $check:expr, $expected:literal
        $(, slider $min:literal ..= $max:literal by $step:literal)?
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, PartialOrd, serde::Serialize)]
        #[serde(transparent)]
        $vis struct $name($ty);

        impl $name {
            pub const fn get(self) -> $ty {
                self.0
            }

            pub fn new($value: $ty) -> ::std::result::Result<Self, ::std::string::String> {
                if $check {
                    ::std::result::Result::Ok(Self($value))
                } else {
                    ::std::result::Result::Err(format!("{:?} is not {}", $value, $expected))
                }
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> ::std::result::Result<Self, D::Error> {
                let raw = <$ty>::deserialize(deserializer)?;
                Self::new(raw).map_err(serde::de::Error::custom)
            }
        }

        $crate::core_bounded!(@default $name $(, $default)?);
        $crate::core_bounded!(@shape $name $(, $min, $max, $step)?);
    };
    (@default $name:ident) => {};
    (@default $name:ident, $default:expr) => {
        impl ::std::default::Default for $name {
            fn default() -> Self {
                Self($default)
            }
        }
    };
}

pub use crate::{core_bounded as bounded, core_choices as choices, core_text as text};

pub mod paths {
    use std::path::PathBuf;

    #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub struct Place(pub PathBuf);

    impl Place {
        pub fn new(path: PathBuf) -> Self {
            Self(path)
        }
        pub fn as_path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Place {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl std::ops::Deref for Place {
        type Target = std::path::Path;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    pub fn config_home() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Luffy")
            .join("config")
    }

    pub fn cache_home() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Luffy")
            .join("cache")
    }

    pub fn configured(_key: &str) -> Option<PathBuf> {
        None
    }
}

pub mod gpu {
    #[derive(Debug, Clone)]
    pub struct Gpu {
        pub name: String,
        pub pci_slot: Option<String>,
        pub vendor: u32,
        pub device: String,
        pub memory: u64,
        pub boot: bool,
    }

    impl Gpu {
        pub fn device_id(&self) -> Option<u32> {
            u32::from_str_radix(self.device.trim_start_matches("0x"), 16).ok()
        }
    }

    pub fn gpus() -> Vec<Gpu> {
        Vec::new()
    }
}

pub mod hud {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
    pub enum Level {
        #[default]
        Off,
        Mini,
        Fps,
        Frame,
        Full,
        Ultra,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum Corner {
        #[default]
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
    }

    impl Corner {
        pub fn right(self) -> bool {
            matches!(self, Self::TopRight | Self::BottomRight)
        }
        pub fn bottom(self) -> bool {
            matches!(self, Self::BottomLeft | Self::BottomRight)
        }
    }

    pub fn level() -> Level {
        Level::Off
    }

    pub fn corner() -> Corner {
        Corner::TopLeft
    }
}

pub use crate::bench_stats;

pub mod achievements {
    #[derive(Debug, Clone, Default)]
    pub struct Toast;
    #[derive(Debug, Clone, Default)]
    pub struct ToastView {
        pub id: String,
        pub name: String,
        pub description: String,
        pub alpha: f32,
        pub slide: f32,
        pub progress: f32,
        pub icon: Option<String>,
        pub gamerscore: u32,
    }
    pub fn poll() -> Option<Toast> {
        None
    }
    pub fn shown_toast() -> Option<ToastView> {
        None
    }
}

pub mod exit_sign {
    pub fn asking() -> bool {
        false
    }
    pub fn shown() -> Option<f32> {
        None
    }
    pub fn seconds_left(_held: f32) -> f32 {
        0.0
    }
}

pub use crate::measurement;
