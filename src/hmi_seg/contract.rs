//! Declarative, neutral contract for an optional user-supplied segmentation model.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum SemanticClass {
    Background,
    PipeEquipment,
    StaticText,
    DynamicValue,
    DynamicMode,
    Alarm,
    ProcessSymbol,
}

impl SemanticClass {
    pub fn from_id(id: u8) -> Self {
        const ROLES: [SemanticClass; 7] = [
            SemanticClass::Background,
            SemanticClass::PipeEquipment,
            SemanticClass::StaticText,
            SemanticClass::DynamicValue,
            SemanticClass::DynamicMode,
            SemanticClass::Alarm,
            SemanticClass::ProcessSymbol,
        ];
        ROLES.get(id as usize).copied().unwrap_or(Self::Background)
    }
    pub fn is_static(self) -> bool {
        matches!(
            self,
            Self::PipeEquipment | Self::StaticText | Self::ProcessSymbol
        )
    }
    fn action(self) -> Action {
        match self {
            Self::Background => Action::PreserveBackground,
            Self::PipeEquipment | Self::StaticText | Self::ProcessSymbol => Action::PreserveStatic,
            Self::DynamicValue => Action::RemoveValue,
            Self::DynamicMode => Action::RemoveStatus,
            Self::Alarm => Action::RemoveAlarm,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    PreserveBackground,
    PreserveStatic,
    RemoveValue,
    RemoveStatus,
    RemoveAlarm,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Class {
    pub id: u8,
    pub name: String,
    pub role: SemanticClass,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub schema: u32,
    pub model_file: String,
    pub model_sha256: String,
    pub input_name: String,
    pub output_name: String,
    pub license: String,
    pub author: String,
    /// Local use does not imply permission to redistribute weights.
    #[serde(default)]
    pub redistributable: bool,
    pub classes: Vec<Class>,
}

impl Contract {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == 1, "Contrato de segmentação incompatível");
        ensure!(
            Path::new(&self.model_file)
                .file_name()
                .and_then(|p| p.to_str())
                == Some(self.model_file.as_str())
                && !self.model_file.contains(['/', '\\'])
                && self.model_file.ends_with(".onnx"),
            "Nome do modelo inválido"
        );
        ensure!(
            self.model_sha256.len() == 64
                && self.model_sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "SHA-256 do modelo inválido"
        );
        ensure!(
            !self.input_name.is_empty() && !self.output_name.is_empty(),
            "Tensores sem nome"
        );
        ensure!(
            !self.license.trim().is_empty() && !self.author.trim().is_empty(),
            "Origem/licença do modelo ausente"
        );
        ensure!(
            !self.classes.is_empty() && self.classes.len() <= 64,
            "Mapa de classes inválido"
        );
        let mut ids = vec![false; self.classes.len()];
        for class in &self.classes {
            let id = usize::from(class.id);
            ensure!(
                id < ids.len() && !ids[id],
                "Classes repetidas ou não contíguas"
            );
            ensure!(
                !class.name.trim().is_empty() && class.action == class.role.action(),
                "Ação incompatível com a classe"
            );
            ids[id] = true;
        }
        ensure!(
            self.classes
                .iter()
                .any(|c| c.role == SemanticClass::Background),
            "Classe de fundo ausente"
        );
        Ok(())
    }

    pub fn read(model: &Path) -> Result<Self> {
        let metadata = model.with_extension("json");
        ensure!(
            metadata.metadata()?.len() <= 1024 * 1024,
            "Contrato excede 1 MiB"
        );
        let contract: Self = serde_json::from_slice(&fs::read(metadata)?)?;
        contract.validate()?;
        ensure!(
            model.file_name().and_then(|p| p.to_str()) == Some(contract.model_file.as_str()),
            "Contrato aponta para outro modelo"
        );
        ensure!(
            model.metadata()?.len() <= 512 * 1024 * 1024,
            "Modelo excede 512 MiB"
        );
        let bytes = fs::read(model).context("Não foi possível ler o modelo opcional")?;
        ensure!(
            format!("{:x}", Sha256::digest(bytes)) == contract.model_sha256.to_ascii_lowercase(),
            "Integridade do modelo opcional inválida"
        );
        Ok(contract)
    }

    pub fn role(&self, id: u8) -> SemanticClass {
        self.classes
            .iter()
            .find(|c| c.id == id)
            .map_or(SemanticClass::Background, |c| c.role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_json_class_map_controls_semantics_and_rejects_unsafe_actions() {
        let mut contract: Contract = serde_json::from_str(include_str!(
            "../../tests/fixtures/hmi_canvas_seg_synthetic.json"
        ))
        .unwrap();
        contract.validate().unwrap();
        contract.classes.swap(1, 3);
        contract.classes[1].id = 1;
        contract.classes[3].id = 3;
        assert_eq!(contract.role(1), SemanticClass::DynamicValue);
        assert_eq!(contract.role(3), SemanticClass::PipeEquipment);
        contract.classes[3].action = Action::RemoveValue;
        assert!(contract.validate().is_err());
    }
}
