use std::fmt;
use std::io;

use na_apk::ApkError;

#[derive(Debug)]
pub enum PackError {
    Io(io::Error),
    Apk(ApkError),
    InvalidPayload(String),
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "erro de E/S no empacotador: {e}"),
            Self::Apk(e) => write!(f, "erro ao ler APK: {e}"),
            Self::InvalidPayload(msg) => write!(f, "payload embutido inválido: {msg}"),
        }
    }
}

impl std::error::Error for PackError {}

impl From<io::Error> for PackError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<ApkError> for PackError {
    fn from(err: ApkError) -> Self {
        Self::Apk(err)
    }
}
