//! Asks the real YouTube Music, signed out: `cargo run -p engine --example live -- search "daft punk"`.
use engine::client::{Account, Client, Filter};
use engine::model::{Entry, Target};
use engine::streams::Streams;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |i: usize| args.get(i).map_or("", String::as_str);
    let client = Arc::new(Client::new(Account::default()));
    let t = Instant::now();
    match a(0) {
        "search" => {
            let f = client.search(a(1), Filter::EACH[a(2).parse().unwrap_or(0)]).unwrap();
            println!("{} songs {} artists {} albums {} playlists", f.songs.len(), f.artists.len(), f.albums.len(), f.playlists.len());
            f.songs.iter().take(4).for_each(|s| println!("{s:?}"));
            [&f.artists, &f.albums, &f.playlists].iter().flat_map(|l| l.iter().take(2)).for_each(|c| println!("{c:?}"));
        }
        "page" => {
            let p = client.page(&Target { id: a(1).into(), params: a(2).into() }).unwrap();
            println!("{:?}\nfilters {:?}\nnext {}", p.header, p.filters.iter().map(|f| &f.0).collect::<Vec<_>>(), p.next.is_some());
            for s in &p.sections {
                let first = s.entries.first().map(|e| match e {
                    Entry::Track(t) => format!("{} — {:?}", t.title, t.artists),
                    Entry::Card(c) => format!("{} {} — {}", c.key, c.title, c.subtitle),
                });
                println!(
                    "[{}] {:?} rows {} entries {} buttons {} more {} round {} | {first:?}",
                    s.title,
                    s.layout,
                    s.rows,
                    s.entries.len(),
                    s.buttons.len(),
                    s.more.is_some(),
                    s.round
                );
            }
        }
        "list" => {
            let mut c = client.collection(a(1)).unwrap();
            println!("{:?}\n{} tracks, more {}", c.header, c.tracks.len(), c.next.is_some());
            c.tracks.iter().take(3).for_each(|s| println!("{s:?}"));
            while let Some(n) = c.next {
                c = client.more_tracks(&n).unwrap();
                println!("+{}", c.tracks.len());
            }
        }
        "around" => {
            let r = client.radio(Some(a(1)), None).unwrap();
            println!("radio {} more {} first {:?}", r.tracks.len(), r.next.is_some(), r.tracks.iter().take(3).map(|t| &t.title).collect::<Vec<_>>());
            let l = client.lyrics(a(1)).unwrap();
            println!("lyrics {:?}", l.map(|l| (l.synced, l.lines.len(), l.source, l.lines[0].clone())));
            println!("credits {:?}", client.credits(a(1), None).unwrap());
        }
        "stream" => {
            let s = Streams::new(client, None);
            for v in &args[1..] {
                let t = Instant::now();
                match s.find(v, false) {
                    Ok(s) => println!("{v}: itag {} {} bytes {}s from {:?}, {:?}", s.itag, s.bytes, s.seconds, s.app, t.elapsed()),
                    Err(e) => println!("{v}: {e} {:?}", t.elapsed()),
                }
            }
        }
        // What picture each video has, then two seconds of the first from 30 s in, saved as a PPM file.
        "video" => {
            let streams = Arc::new(Streams::new(client.clone(), None));
            for v in &args[1..] {
                let t = Instant::now();
                match streams.find_picture(v, u32::MAX, false) {
                    Ok(p) => println!("{v}: {}p of {:?}, itag {} {} bytes from {:?}, {:?}", p.height, p.heights, p.stream.itag, p.stream.bytes, p.stream.app, t.elapsed()),
                    Err(e) => println!("{v}: {e} {:?}", t.elapsed()),
                }
            }
            let begun = Instant::now();
            let clock = move || Some((if begun.elapsed().as_secs() < 8 { 30. } else { 90. } + begun.elapsed().as_secs_f64(), true));
            let screen = engine::video::Screen::start(client, streams, a(1), u32::MAX, (1280, 720), Box::new(clock), || ());
            let (mut n, mut late) = (0, vec![]);
            while begun.elapsed().as_secs() < 14 {
                if let Some(f) = screen.take() {
                    n += 1;
                    late.push(begun.elapsed().as_secs_f32());
                    if n == 60 {
                        let rgb: Vec<u8> = f.bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
                        std::fs::write("logs/os/frame.ppm", [format!("P6 {} {} 255\n", f.width, f.height).into_bytes(), rgb].concat()).unwrap();
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let gap = late.windows(2).map(|w| w[1] - w[0]).fold(0., f32::max);
            println!("{n} pictures, first at {:?}, longest gap {gap:.2}s, {:?}", late.first(), screen.status());
        }
        // Plays silently for a few seconds, jumps ahead twice, then to the end.
        "play" => {
            let streams = Arc::new(Streams::new(client.clone(), None));
            let p = engine::audio::Player::new(client, streams, || ());
            p.set_volume(0.);
            p.load(a(1), 0., true);
            for step in 0..28 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let s = p.status();
                println!("{:.1}s {:?} {:.2}/{:.1}", t.elapsed().as_secs_f32(), s.phase, s.position, s.duration);
                match step {
                    6 => p.seek(s.duration * 0.6),
                    12 => p.seek(20.),
                    16 => p.set_playing(false),
                    18 => p.set_playing(true),
                    20 => p.seek(s.duration - 2.),
                    _ => {}
                }
            }
        }
        "raw" => {
            let body = serde_json::from_str(a(2)).unwrap();
            println!("{:#}", client.call(engine::client::App::Music, a(1), body).unwrap());
            return;
        }
        _ => println!("raw ENDPOINT JSON | search TEXT [0-4] | page ID [PARAMS] | list ID | around VIDEO | stream VIDEO..."),
    }
    println!("{:?}", t.elapsed());
}
