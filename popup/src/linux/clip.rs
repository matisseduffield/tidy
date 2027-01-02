//! The clipboard for what isn't secret. See `desk` for who holds on to it.

pub fn read() -> Option<String> { crate::desk::with_board(|board| board.get_text()).ok() }
pub fn write(text: &str) { let _ = crate::desk::with_board(|board| board.set_text(text)); }
