mod preview;
mod window;
mod app;
mod renderer;
mod preview_cache;
mod global_state;
use global_state::GlobalState;

fn main() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (ev_loop, mut window_manager) = rt.block_on(window::WindowHandler::new(GlobalState::new(&rt)));

    ev_loop.run_app(&mut window_manager).unwrap();
}
