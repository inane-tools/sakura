use gpui::*;
struct V;
impl Render for V { fn render(&mut self,_:&mut Window,_:&mut Context<Self>)->impl IntoElement{ div().size_full().bg(rgb(0x202020)).child("hi") } }
fn main(){ gpui_platform::application().run(|cx:&mut App|{ cx.open_window(WindowOptions::default(),|_,cx|cx.new(|_|V)).unwrap(); }); }
