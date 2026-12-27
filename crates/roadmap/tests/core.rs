//! Everything up to the drawing, with no window and no model.

use promto_roadmap::{
    brief::{self, Chapter, Page, Progress, Prompt, Scope, Source},
    graph::{Direction, End, Line, Shape},
    layout::{Layout, Rect, layout},
    mermaid::{extract, parse},
};

const TIDES: &str = include_str!("tides.mmd");

fn place(text: &str) -> (promto_roadmap::Roadmap, Layout) {
    let map = parse(text).unwrap();
    let made = layout(&map, &vec![[200.0, 60.0]; map.nodes.len()], &vec![[120.0, 24.0]; map.groups.len()]);
    (map, made)
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01 || a.y + a.h <= b.y + 0.01 || b.y + b.h <= a.y + 0.01
}

fn within(a: &Rect, b: &Rect) -> bool {
    a.x >= b.x - 0.01 && a.y >= b.y - 0.01 && a.x + a.w <= b.x + b.w + 0.01 && a.y + a.h <= b.y + b.h + 0.01
}

/// What must hold for any map at all.
fn check(map: &promto_roadmap::Roadmap, made: &Layout) {
    let all = Rect { x: 0.0, y: 0.0, w: made.size[0], h: made.size[1] };
    for (i, a) in made.nodes.iter().enumerate() {
        assert!(within(a, &all), "{} is on the map: {a:?} in {all:?}", map.nodes[i].id);
        for (j, b) in made.nodes.iter().enumerate().skip(i + 1) {
            assert!(apart(a, b), "{} and {} overlap", map.nodes[i].id, map.nodes[j].id);
        }
        for (g, group) in made.groups.iter().enumerate() {
            let Some(group) = group else { continue };
            if map.nodes[i].group == Some(g) {
                assert!(within(a, group), "{} is in its group", map.nodes[i].id);
            } else {
                assert!(apart(a, group), "{} is not in group {g}", map.nodes[i].id);
            }
        }
    }
    for r in &made.routes {
        for p in r.curves.iter().flatten().chain([&r.start, &r.label]) {
            assert!(p.iter().all(|v| v.is_finite()));
        }
    }
}

#[test]
fn reads_what_models_write() {
    let answer = format!("Here is your roadmap:\n\n```mermaid\n{TIDES}\n```\nEnjoy --> it");
    let map = parse(&answer).unwrap();
    assert_eq!((map.groups.len(), map.nodes.len()), (3, 8));
    assert_eq!(map.groups[0].title, "The moon's pull");
    let node = |id: &str| map.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node("a").title, "Gravity weakens");
    assert_eq!(node("a").detail, "Water nearer the moon is pulled harder");
    assert_eq!((node("a").page, node("a").group), (Some(1), Some(0)));
    assert_eq!((node("c").shape, node("f").shape), (Shape::Decision, Shape::Round));
    let stages = map.edges.iter().filter(|e| matches!((e.from, e.to), (End::Group(_), End::Group(_)))).count();
    assert_eq!(stages, 2);
    assert_eq!(extract(&answer).unwrap(), TIDES.trim_end());
}

#[test]
fn links_of_every_kind() {
    let map = parse(
        "graph LR;\n a-->b; b --- c\nc -- why not --> d\nd -->|\"yes; no\"| e & f\ne -.-> g\nf -. maybe .-> g\ng ==> h\n\
         a-1 --> b_2\nh <--> a\n%% no --> no\nstyle a fill:#f00\nclick a \"https://example.com\"\nnot a line at all\n x[\"open",
    )
    .unwrap();
    assert_eq!(map.direction, Direction::Right);
    let name = |e: End| match e {
        End::Node(i) => map.nodes[i].id.as_str(),
        End::Group(_) => "group",
    };
    let got: Vec<_> =
        map.edges.iter().map(|e| (name(e.from), name(e.to), e.label.as_str(), e.line, e.arrow)).collect();
    use Line::*;
    assert_eq!(
        got,
        [
            ("a", "b", "", Solid, true),
            ("b", "c", "", Solid, false),
            ("c", "d", "why not", Solid, true),
            ("d", "e", "yes; no", Solid, true),
            ("d", "f", "yes; no", Solid, true),
            ("e", "g", "", Dotted, true),
            ("f", "g", "maybe", Dotted, true),
            ("g", "h", "", Thick, true),
            ("a-1", "b_2", "", Solid, true),
            ("h", "a", "", Solid, true),
        ]
    );
    assert!(map.nodes.iter().all(|n| n.id != "x"), "half a label is not a node yet");
}

#[test]
fn labels_lose_their_markup() {
    let one = |label: &str| parse(&format!("flowchart TD\na[{label}] --> b")).unwrap().nodes[0].clone();
    let n = one("\"**Box<T>** (heap) &amp; #quot;x#quot;<br>Owns a value<br />pp. 12-14\"");
    // <T> reads as a tag. Better lost than drawn as markup.
    assert_eq!((n.title.as_str(), n.detail.as_str(), n.page), ("Box (heap) & \"x\"", "Owns a value", Some(12)));
    assert_eq!(one("Page 3 of the plan").page, None);
    assert_eq!(one("Plain words").title, "Plain words");
    assert_eq!(one("\"a < b\"").title, "a < b");
    assert_eq!(one("潮汐<br/>月の引力<br/>p. 2").title, "潮汐");
}

#[test]
fn nothing_to_draw_is_an_error() {
    for bad in ["", "I cannot do that.", "graph theory is about\nnodes", "flowchart TD\n", "```mermaid\nsequenceDiagram\na->>b: x\n```"] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn any_text_is_survived() {
    // Every beginning of an answer is drawn while it arrives.
    for (i, _) in TIDES.char_indices() {
        if let Ok(map) = parse(&TIDES[..i]) {
            check(&map, &layout(&map, &vec![[200.0, 60.0]; map.nodes.len()], &vec![[90.0, 24.0]; map.groups.len()]));
        }
    }
    let long = (0..2000).fold("flowchart TD\n".to_owned(), |t, i| t + &format!("n{i} --> n{}\n", (i * 7 + 3) % 500));
    let began = std::time::Instant::now();
    let (map, made) = place(&long);
    assert!(map.nodes.len() <= 200);
    check(&map, &made);
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}

#[test]
fn stages_follow_each_other() {
    let (map, made) = place(TIDES);
    check(&map, &made);
    let tops: Vec<f32> = made.groups.iter().map(|g| g.unwrap().y).collect();
    assert!(tops.is_sorted_by(|a, b| a < b), "{tops:?}");
    for r in &made.routes {
        let e = &map.edges[r.edge];
        let (End::Node(a), End::Node(b)) = (e.from, e.to) else { continue };
        let (a, b) = (made.nodes[a], made.nodes[b]);
        assert!(a.y + a.h <= b.y, "links point down");
        assert_eq!(r.start, [a.x + a.w / 2.0, a.y + a.h]);
        assert_eq!(r.curves.last().unwrap()[2], [b.x + b.w / 2.0, b.y]);
    }
    assert_eq!(made.routes.len(), map.edges.len());

    let (map, made) = place(&TIDES.replacen("TD", "LR", 1));
    check(&map, &made);
    let lefts: Vec<f32> = made.groups.iter().map(|g| g.unwrap().x).collect();
    assert!(lefts.is_sorted_by(|a, b| a < b), "{lefts:?}");
}

#[test]
fn stages_nobody_linked_keep_their_order() {
    let (map, made) = place("flowchart TD\nsubgraph One\na[A]\nend\nsubgraph Two\nb[B]\nend\nsubgraph Three\nc[C]\nend");
    check(&map, &made);
    assert!(made.nodes[0].y < made.nodes[1].y && made.nodes[1].y < made.nodes[2].y);
}

#[test]
fn circles_fans_and_long_links() {
    for text in [
        "flowchart TD\na --> b --> c --> a",
        "flowchart TD\na --> a\na --> b\nb --> a",
        "flowchart TD\nr --> a & b & c & d & e & f & g & h & i --> z",
        "flowchart LR\na --> b --> c --> d --> e\na --> e\nb --> e\ne --> a",
        "flowchart TD\nsubgraph s\na-->b\nend\nsubgraph t\nc\nend\nt --> s\nb --> c\ns --> a\nd --> t\nd --> b",
        "flowchart TD\nsubgraph out\nsubgraph in\na\nend\nend\nout --> b\nin --> b\nb --> a",
    ] {
        let (map, made) = place(text);
        check(&map, &made);
    }
    let (_, made) = place("flowchart TD\nr --> a & b & c & d & e & f & g & h & i");
    assert!(made.size[0] <= 1100.0, "a long row is split: {:?}", made.size);
}

fn book(pages: usize, chars: usize) -> Source {
    let word = |i: usize| if i == 7 { "neap " } else { "tide " };
    Source {
        title: "The \"Tidal\" Clock".into(),
        pages: (0..pages).map(|i| Page { number: i + 1, text: word(i).repeat(chars / 5) }).collect(),
        chapters: vec![Chapter { title: "One".into(), depth: 0, pages: 0..2 }],
    }
}

/// A model that writes down what it was asked.
fn asked(source: &Source, scope: Scope, budget: usize) -> (Vec<Prompt>, Vec<Progress>, brief::Drawn) {
    let (mut prompts, mut told) = (Vec::new(), Vec::new());
    let drawn = brief::draw(
        source,
        &scope,
        budget,
        &mut |p, say| {
            prompts.push(p.clone());
            for piece in if p.system.contains("take notes") { vec!["- a note (p. 1)"] } else { vec!["flowchart TD\n", "a --> b"] } {
                say(piece);
            }
            Ok(())
        },
        &mut |p| told.push(p),
    );
    (prompts, told, drawn.unwrap())
}

#[test]
fn a_short_book_takes_one_question() {
    let (prompts, told, drawn) = asked(&book(3, 100), Scope::Book, 9000);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].text.contains("<page number=\"3\">") && prompts[0].text.contains("The 'Tidal' Clock"));
    assert_eq!(told.last(), Some(&Progress::Drawing("flowchart TD\na --> b".into())));
    assert_eq!((drawn.mermaid.as_str(), drawn.note.as_str()), ("flowchart TD\na --> b", "From 3 of 3 pages"));
}

#[test]
fn a_long_book_is_read_in_parts() {
    let (prompts, told, _) = asked(&book(100, 1000), Scope::Book, 9000);
    let notes = prompts.iter().filter(|p| p.system.contains("take notes")).count();
    assert!((12..=15).contains(&notes), "{notes}");
    assert_eq!(told[0], Progress::Reading { part: 1, of: notes });
    assert_eq!(prompts.len(), notes + 1, "the notes fit one question");
    assert!(prompts.iter().all(|p| p.text.chars().count() < 11_500));
    let all: String = prompts.iter().map(|p| p.text.as_str()).collect();
    assert!((1..=100).all(|i| all.contains(&format!("<page number=\"{i}\">"))), "no page is left out");
}

#[test]
fn a_model_that_ignores_the_limit_still_ends() {
    let mut calls = 0;
    let out = brief::draw(
        &book(200, 3000),
        &Scope::Book,
        2000,
        &mut |p, say| {
            calls += 1;
            assert!(calls < 2000, "it goes on for ever");
            say(&if p.system.contains("take notes") { "word ".repeat(5000) } else { "flowchart TD\na-->b".into() });
            Ok(())
        },
        &mut |_| {},
    );
    assert!(out.is_ok());
}

#[test]
fn a_chapter_and_a_question_take_only_their_pages() {
    let long = book(100, 1000);
    let (prompts, _, drawn) = asked(&long, Scope::Chapter(0), 9000);
    assert!(prompts[0].text.contains("<page number=\"2\">") && !prompts[0].text.contains("<page number=\"3\">"));
    assert!(prompts[0].text.ends_with("the chapter \"One\" only."));
    assert_eq!(drawn.note, "From 2 of 100 pages");

    let (prompts, _, drawn) = asked(&long, Scope::Question("a map of NEAP please".into()), 9000);
    assert_eq!((prompts.len(), drawn.note.as_str()), (1, "From 1 of 100 pages"));
    assert!(prompts[0].text.contains("<page number=\"8\">"));

    // Nothing to search for, so it looks all over the book.
    let (prompts, _, _) = asked(&long, Scope::Question("a study plan".into()), 9000);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].text.contains("<page number=\"1\">") && prompts[0].text.contains("<page number=\"92\">"));
}

#[test]
fn trouble_is_told() {
    let mut empty = book(3, 100);
    empty.pages[1].text.clear();
    assert_eq!(asked(&empty, Scope::Book, 9000).2.note, "From 2 of 3 pages · 1 page has no text yet");
    empty.pages.iter_mut().for_each(|p| p.text.clear());
    let fail = |source: &Source, answer: Result<&'static str, &'static str>| {
        let mut ask = |_: &Prompt, say: &mut dyn FnMut(&str)| answer.map(say).map_err(str::to_owned);
        brief::draw(source, &Scope::Book, 9000, &mut ask, &mut |_| {}).unwrap_err()
    };
    assert!(fail(&empty, Ok("")).contains("no text"));
    assert_eq!(fail(&book(1, 50), Err("Stopped")), "Stopped");
    assert!(fail(&book(1, 50), Ok("Sorry, no.")).ends_with("It said: Sorry, no."));
    assert!(fail(&book(1, 50), Ok("")).contains("empty"));
}

#[test]
fn chapters_end_where_the_next_begins() {
    let row = |t: &str, d, p| (t.to_owned(), d, p);
    let made = brief::chapters(&[row("A", 1, 0), row("A.1", 2, 0), row("A.1.a", 3, 1), row("A.2", 2, 4), row("B", 1, 6)], 10);
    let got: Vec<_> = made.iter().map(|c| (c.title.as_str(), c.depth, c.pages.clone())).collect();
    assert_eq!(got, [("A", 0, 0..6), ("A.1", 1, 0..4), ("A.2", 1, 4..6), ("B", 0, 6..10)]);
    // Without contents, and with contents that point nowhere.
    assert_eq!(brief::chapters(&[], 45).iter().map(|c| c.pages.clone()).collect::<Vec<_>>(), [0..20, 20..40, 40..45]);
    assert_eq!(brief::chapters(&[row("Lost", 0, 99)], 10)[0].title, "Pages 1–10");
}
