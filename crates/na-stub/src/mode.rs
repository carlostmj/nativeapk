use std::path::PathBuf;

/// Origem do aplicativo a ser aberto pelo stub nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StubSource {
    EmbeddedTrailer,
    DirectApk(PathBuf),
}

/// Ação solicitada ao inicializar `na-stub`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StubAction {
    ShowWindow,
    CheckOnly,
}

/// Modo de renderização da janela nativa do stub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StubRenderMode {
    CardGdi,
    OpenGlSurface,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StubLaunchPlan {
    pub source: StubSource,
    pub action: StubAction,
    pub render_mode: StubRenderMode,
}

impl StubLaunchPlan {
    pub fn from_args(args: &[String]) -> Self {
        let action = if args.iter().any(|a| a == "--check") {
            StubAction::CheckOnly
        } else {
            StubAction::ShowWindow
        };

        let render_mode = if args.iter().any(|a| a == "--gl") {
            StubRenderMode::OpenGlSurface
        } else {
            StubRenderMode::CardGdi
        };

        let source = match args.iter().find(|a| !a.starts_with("--")) {
            Some(apk) => StubSource::DirectApk(PathBuf::from(apk)),
            None => StubSource::EmbeddedTrailer,
        };

        Self {
            source,
            action,
            render_mode,
        }
    }
}
