//! Native design system. No player, account, network or database dependencies.
pub mod activity;
pub mod assets;
pub mod components;
pub mod gallery;
pub mod theme;

pub mod layout {
    include!(concat!(env!("OUT_DIR"), "/layout.rs"));
    pub const QUEUE: i32 = 340;
    pub const NOW_PLAYING: i32 = 380;

    pub fn player_height(height: i32) -> i32 {
        if height <= 720 { 60 } else { PLAYER }
    }
}

#[cfg(test)]
mod tests {
    use super::{assets::Icon, layout::*};
    #[test]
    fn desktop_geometry() {
        assert_eq!((SIDEBAR, TOPBAR, GAP, INSET), (240, 56, 8, 24));
        assert_eq!((player_height(720), player_height(721)), (60, 88));
    }
    #[test]
    fn complete_lucide_catalogue() {
        assert_eq!(Icon::ALL.len(), 93);
        for icon in Icon::ALL {
            assert!(icon.source().contains("viewBox=\"0 0 24 24\""));
            assert!(icon.source().contains("stroke=\"currentColor\""));
        }
    }
}
