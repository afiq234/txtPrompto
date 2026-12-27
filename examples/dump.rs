use txtpromto::doc::engine::*;
fn main() {
    let (tx, rx) = std::sync::mpsc::channel();
    let e = Engine::start(move |m| drop(tx.send(m)));
    let a: Vec<String> = std::env::args().collect();
    e.send(ToEngine::Open(a[1].clone().into()));
    let want: usize = a[2].parse().unwrap();
    loop {
        match rx.recv().unwrap() {
            FromEngine::Opened(_, r) => { let b = r.unwrap(); eprintln!("{} pages {} outline {}", b.title, b.len(), b.outline.len()); if let Some(f) = b.flow.get(want) { println!("{}", f.chars.iter().collect::<String>()); return; } }
            FromEngine::Text(_, i, t) if i == want => {
                if a.len() > 3 { for (c, b) in t.chars.iter().zip(&t.boxes) { println!("{c:?} {b:.1?}"); } }
                println!("{}", t.to_markdown()); return;
            }
            _ => {}
        }
    }
}
