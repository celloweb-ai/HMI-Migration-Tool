use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum OutputResolution {
    #[default]
    PiVision3072x1806,
    Experion3702x1940,
    FullHd1920x1080,
    Qhd2560x1440,
    Uhd3840x2160,
    Wuxga1920x1200,
    Template1908x1032,
}

impl OutputResolution {
    pub const ALL: [Self; 7] = [
        Self::PiVision3072x1806,
        Self::Experion3702x1940,
        Self::FullHd1920x1080,
        Self::Qhd2560x1440,
        Self::Uhd3840x2160,
        Self::Wuxga1920x1200,
        Self::Template1908x1032,
    ];
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::PiVision3072x1806 => (3072, 1806),
            Self::Experion3702x1940 => (3702, 1940),
            Self::FullHd1920x1080 => (1920, 1080),
            Self::Qhd2560x1440 => (2560, 1440),
            Self::Uhd3840x2160 => (3840, 2160),
            Self::Wuxga1920x1200 => (1920, 1200),
            Self::Template1908x1032 => (1908, 1032),
        }
    }
}

impl<'de> Deserialize<'de> for OutputResolution {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Index(u8),
            Name(String),
        }
        let stored = Stored::deserialize(deserializer)?;
        let resolution = match stored {
            Stored::Index(0) => Self::FullHd1920x1080,
            Stored::Index(1) => Self::Qhd2560x1440,
            Stored::Index(2) => Self::Uhd3840x2160,
            // The removed 8K preset migrates explicitly to the safe PI Vision default.
            Stored::Index(3 | 5) => Self::PiVision3072x1806,
            Stored::Index(4) => Self::Experion3702x1940,
            Stored::Name(name) => match name.as_str() {
                "PiVision3072x1806" => Self::PiVision3072x1806,
                "Experion3702x1940" => Self::Experion3702x1940,
                "FullHd1920x1080" => Self::FullHd1920x1080,
                "Qhd2560x1440" => Self::Qhd2560x1440,
                "Wuxga1920x1200" => Self::Wuxga1920x1200,
                "Template1908x1032" => Self::Template1908x1032,
                "Uhd3840x2160" => Self::Uhd3840x2160,
                _ => return Err(serde::de::Error::custom("Resolução de saída desconhecida")),
            },
            _ => {
                return Err(serde::de::Error::custom(
                    "Índice legado de resolução inválido",
                ))
            }
        };
        Ok(resolution)
    }
}

/// The legacy field never changes output. Only an explicit output_canvas does.
pub(super) fn pi_vision_only<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<OutputResolution, D::Error> {
    let _legacy = OutputResolution::deserialize(d)?;
    Ok(OutputResolution::PiVision3072x1806)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_8k_migrates_and_new_presets_round_trip_without_numeric_fallback() {
        assert_eq!(
            serde_json::from_str::<OutputResolution>("3").unwrap(),
            OutputResolution::PiVision3072x1806
        );
        for resolution in OutputResolution::ALL {
            assert_eq!(
                serde_json::from_slice::<OutputResolution>(
                    &serde_json::to_vec(&resolution).unwrap()
                )
                .unwrap(),
                resolution
            );
        }
        for invalid in ["6", "-1", "42", "\"8K\""] {
            assert!(serde_json::from_str::<OutputResolution>(invalid).is_err());
        }
    }
}

#[test]
fn canvas_requires_explicit_opt_in_and_survives_session_round_trip() {
    use super::Settings;
    let mut value = serde_json::to_value(Settings::default()).unwrap();
    value.as_object_mut().unwrap().remove("output_canvas");
    value["resolution"] = serde_json::json!("Uhd3840x2160");
    let mut settings: Settings = serde_json::from_value(value).unwrap();
    assert_eq!(settings.size(), (3072, 1806));
    for preset in OutputResolution::ALL {
        settings.output_canvas = Some(preset);
        let saved = serde_json::to_vec(&settings.operational()).unwrap();
        let loaded: Settings = serde_json::from_slice(&saved).unwrap();
        assert_eq!(loaded.operational().size(), preset.size());
    }
}
