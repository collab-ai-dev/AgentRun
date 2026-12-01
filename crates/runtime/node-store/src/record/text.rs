//! Closed sets stored by their text, and serde for the counters the identity crate leaves bare.

/// Defines a closed set stored by its text: `as_str`, `parse`, `ALL`, `Display` and serde
/// through the text.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)*
        }

        impl $name {
            /// Every member.
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];

            /// The stored text.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)*
                }
            }

            /// The member of a stored text.
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some($name::$variant),)*
                    _ => None,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
                $name::parse(&text).ok_or_else(|| {
                    serde::de::Error::custom(format!(
                        "{:?} is not a {}", text, stringify!($name)
                    ))
                })
            }
        }
    };
}

pub(crate) use text_enum;

/// Serde of a [`agentrun_identity::Tenancy`] as its number.
pub(crate) mod tenancy {
    use agentrun_identity::Tenancy;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(value: &Tenancy, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(value.0)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Tenancy, D::Error> {
        u64::deserialize(d).map(Tenancy)
    }
}

/// Serde of an [`agentrun_identity::ExecutionGeneration`] as its number.
pub(crate) mod generation {
    use agentrun_identity::ExecutionGeneration;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        value: &ExecutionGeneration,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_u64(value.0)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<ExecutionGeneration, D::Error> {
        u64::deserialize(d).map(ExecutionGeneration)
    }
}

/// Serde of an optional [`agentrun_error::Disposition`] as its text.
pub(crate) mod disposition {
    use agentrun_error::Disposition;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Disposition>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(disposition) => s.serialize_str(disposition.as_str()),
            None => s.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Disposition>, D::Error> {
        let text = <Option<std::borrow::Cow<'de, str>>>::deserialize(d)?;
        text.map(|text| {
            text.parse()
                .map_err(|_| serde::de::Error::custom(format!("{text:?} is not a disposition")))
        })
        .transpose()
    }
}
