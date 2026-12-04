//! The renderer values a user can ask for, and where a request came from.

use std::fmt;

/// A native UI renderer (ADR-0006 § Renderer override).
///
/// gpui always renders through wgpu and ignores `WGPU_BACKEND`, so each value
/// is a loader configuration, not a wgpu backend. The spellings match the
/// persisted `[ui].renderer` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Renderer {
    /// No loader changes; gpui picks the adapter. Falls back to the CPU chain
    /// when no window opens.
    Auto,
    /// The GPU's Vulkan driver (no loader changes, named explicitly).
    Vulkan,
    /// The GPU's GL driver through EGL: every Vulkan driver is hidden.
    Gl,
    /// Mesa lavapipe, a CPU Vulkan driver.
    Lavapipe,
    /// Mesa llvmpipe through EGL, a CPU GL driver; Vulkan is hidden.
    LlvmpipeGl,
}

impl Renderer {
    /// Every accepted value.
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Vulkan,
        Self::Gl,
        Self::Lavapipe,
        Self::LlvmpipeGl,
    ];

    /// The canonical spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Gl => "gl",
            Self::Lavapipe => "lavapipe",
            Self::LlvmpipeGl => "llvmpipe-gl",
        }
    }

    /// Parses an exact canonical spelling (no trimming or case folding), or
    /// `software`, the documented alias for [`Self::Lavapipe`].
    pub fn parse(value: &str) -> Option<Self> {
        if value == "software" {
            return Some(Self::Lavapipe);
        }
        Self::ALL.into_iter().find(|r| r.as_str() == value)
    }

    /// How far down the fallback ladder this renderer sits: GPU Vulkan (or
    /// `auto`, which prefers it) 0, GPU GL 1, lavapipe 2, llvmpipe-GL 3.
    pub fn level(self) -> u8 {
        match self {
            Self::Auto | Self::Vulkan => 0,
            Self::Gl => 1,
            Self::Lavapipe => 2,
            Self::LlvmpipeGl => 3,
        }
    }

    /// One level down after this renderer crashed (vulkan → gl → lavapipe →
    /// llvmpipe-GL); llvmpipe-GL is the floor and stays.
    pub fn step_down(self) -> Self {
        match self {
            Self::Auto | Self::Vulkan => Self::Gl,
            Self::Gl => Self::Lavapipe,
            Self::Lavapipe | Self::LlvmpipeGl => Self::LlvmpipeGl,
        }
    }

    /// Whether this renderer draws on the CPU.
    pub fn is_cpu(self) -> bool {
        matches!(self, Self::Lavapipe | Self::LlvmpipeGl)
    }

    /// The renderer to try after this one failed to open a window, or `None`
    /// at the end of the chain (`auto`/GPU → lavapipe → llvmpipe-GL).
    pub fn next_fallback(self) -> Option<Self> {
        match self {
            Self::Auto | Self::Vulkan | Self::Gl => Some(Self::Lavapipe),
            Self::Lavapipe => Some(Self::LlvmpipeGl),
            Self::LlvmpipeGl => None,
        }
    }
}

impl fmt::Display for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where the effective renderer request came from, highest precedence first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestSource {
    /// An internal relaunch after the previous attempt opened no window.
    Fallback,
    /// The `--renderer` command-line flag.
    Flag,
    /// The `CROSSHOOK_RENDERER` environment variable.
    Env,
    /// `[ui].renderer` in `settings.toml`.
    Settings,
    /// Nothing asked; `auto`.
    Default,
}

impl RequestSource {
    /// Stable name for logs and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Settings => "settings",
            Self::Default => "default",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_round_trip_exactly() {
        for renderer in Renderer::ALL {
            assert_eq!(Renderer::parse(renderer.as_str()), Some(renderer));
            assert_eq!(Renderer::parse(&renderer.as_str().to_uppercase()), None);
        }
        assert_eq!(Renderer::parse(" gl"), None);
        assert_eq!(Renderer::parse("wgpu"), None);
        assert_eq!(Renderer::parse("software"), Some(Renderer::Lavapipe));
    }

    #[test]
    fn fallback_chain_ends_on_llvmpipe_gl() {
        assert_eq!(Renderer::Auto.next_fallback(), Some(Renderer::Lavapipe));
        assert_eq!(Renderer::Gl.next_fallback(), Some(Renderer::Lavapipe));
        assert_eq!(Renderer::Vulkan.next_fallback(), Some(Renderer::Lavapipe));
        assert_eq!(
            Renderer::Lavapipe.next_fallback(),
            Some(Renderer::LlvmpipeGl)
        );
        assert_eq!(Renderer::LlvmpipeGl.next_fallback(), None);
        assert!(Renderer::Lavapipe.is_cpu() && Renderer::LlvmpipeGl.is_cpu());
        assert!(!Renderer::Gl.is_cpu());
    }

    #[test]
    fn crash_step_down_walks_the_ladder_and_stops_at_the_floor() {
        assert_eq!(Renderer::Auto.step_down(), Renderer::Gl);
        assert_eq!(Renderer::Vulkan.step_down(), Renderer::Gl);
        assert_eq!(Renderer::Gl.step_down(), Renderer::Lavapipe);
        assert_eq!(Renderer::Lavapipe.step_down(), Renderer::LlvmpipeGl);
        assert_eq!(Renderer::LlvmpipeGl.step_down(), Renderer::LlvmpipeGl);
        for renderer in Renderer::ALL {
            assert!(renderer.step_down().level() >= renderer.level());
        }
    }
}
