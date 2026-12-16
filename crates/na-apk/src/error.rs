use std::fmt;

use crate::axml::AxmlError;

#[derive(Debug)]
pub enum ApkError {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    MissingManifest,
    Manifest(AxmlError),
}

impl fmt::Display for ApkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "erro de E/S ao abrir APK: {e}"),
            Self::Zip(e) => write!(f, "APK ZIP inválido: {e}"),
            Self::MissingManifest => write!(f, "AndroidManifest.xml não encontrado no APK"),
            Self::Manifest(e) => write!(f, "falha ao decodificar AndroidManifest.xml: {e}"),
        }
    }
}

impl std::error::Error for ApkError {}

impl From<std::io::Error> for ApkError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<zip::result::ZipError> for ApkError {
    fn from(err: zip::result::ZipError) -> Self {
        Self::Zip(err)
    }
}

impl From<AxmlError> for ApkError {
    fn from(err: AxmlError) -> Self {
        Self::Manifest(err)
    }
}
