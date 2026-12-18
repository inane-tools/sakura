use std::time::Instant;
fn main() {
    let source = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let t = Instant::now();
    let code = engine::player_js::PlayerCode::extract(&source).unwrap();
    println!("extract {:?} size {} sts {}", t.elapsed(), code.size(), code.signature_timestamp);
    std::fs::write("logs/cut.js", serde_json::to_string(&code).unwrap()).unwrap();
    let t = Instant::now();
    let mut s = engine::player_js::Solver::new(&code).unwrap();
    println!("load {:?}", t.elapsed());
    let t = Instant::now();
    println!("{:?} {:?}", s.solve("abcdefghijklmnop", "sig", "AOq0QJ8wRQIhAKbcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghij"), t.elapsed());
}
