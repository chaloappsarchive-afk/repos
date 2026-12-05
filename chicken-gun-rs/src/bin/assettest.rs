// headless asset sanity check (native only): decoders, colliders, spawn probe
mod json {
    include!("../json.rs");
}
mod qoi {
    include!("../qoi.rs");
}
mod cgm {
    include!("../cgm.rs");
}
mod collider {
    include!("../collider.rs");
}

use collider::Collider;
use glam::Vec3;

fn main() {
    let mut fail = 0;
    let txt = std::fs::read_to_string("assets/scene/SmallTown.json").unwrap();
    let doc = json::Json::parse(&txt).expect("scene parse");
    let colliders: Vec<Collider> = doc
        .get("colliders")
        .and_then(|c| c.as_arr())
        .unwrap()
        .iter()
        .filter_map(Collider::from_json)
        .collect();
    println!("colliders: {}", colliders.len());
    assert!(colliders.len() > 1000);

    let buckets = doc.get("buckets").and_then(|b| b.as_arr()).unwrap();
    println!("buckets: {}", buckets.len());
    let (mut ok, mut verts_total, mut tris) = (0usize, 0usize, 0usize);
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for b in buckets.iter().take(80) {
        let mesh = b.get("mesh").and_then(|m| m.as_str()).unwrap();
        let data = std::fs::read(format!("assets/{}", mesh)).unwrap();
        match cgm::Cgm::decode(&data) {
            Ok(c) => {
                verts_total += c.verts.len();
                tris += c.indices.len() / 3;
                for v in &c.verts {
                    xmin = xmin.min(v[0]);
                    xmax = xmax.max(v[0]);
                    ymin = ymin.min(v[1]);
                    ymax = ymax.max(v[1]);
                }
                ok += 1;
            }
            Err(e) => {
                eprintln!("FAIL {}: {}", mesh, e);
                fail += 1;
            }
        }
    }
    println!(
        "cgm ok {} fail {} verts {} tris {} x[{:.1} {:.1}] y[{:.1} {:.1}]",
        ok, fail, verts_total, tris, xmin, xmax, ymin, ymax
    );
    assert_eq!(fail, 0);

    let chicken = std::fs::read_to_string("assets/chicken.json").unwrap();
    let cd = json::Json::parse(&chicken).unwrap();
    let rig = cd.get("rig").and_then(|r| r.as_arr()).unwrap();
    for p in rig {
        let mesh = p.get("mesh").and_then(|m| m.as_str()).unwrap();
        let data = std::fs::read(format!("assets/{}", mesh)).unwrap();
        cgm::Cgm::decode(&data).unwrap_or_else(|e| panic!("{}: {}", mesh, e));
    }
    let weps = cd.get("weapons").and_then(|w| w.as_arr()).unwrap();
    for w in weps {
        for p in w.get("parts").and_then(|p| p.as_arr()).unwrap() {
            let mesh = p.get("mesh").and_then(|m| m.as_str()).unwrap();
            let data = std::fs::read(format!("assets/{}", mesh)).unwrap();
            cgm::Cgm::decode(&data).unwrap_or_else(|e| panic!("{}: {}", mesh, e));
        }
    }
    println!("rig {} parts, {} weapons: all meshes decode OK", rig.len(), weps.len());

    let mut qok = 0;
    for entry in std::fs::read_dir("assets/textures").unwrap() {
        let p = entry.unwrap().path();
        if p.extension().map_or(false, |e| e == "qoi") {
            let data = std::fs::read(&p).unwrap();
            match qoi::decode(&data) {
                Ok((w, h, buf)) => {
                    assert_eq!(buf.len(), (w * h * 4) as usize);
                    qok += 1;
                }
                Err(e) => {
                    eprintln!("QOI FAIL {:?}: {}", p, e);
                    fail += 1;
                }
            }
        }
    }
    println!("qoi textures ok {}", qok);
    assert_eq!(fail, 0);

    let spawn = probe_spawn(&colliders);
    println!("spawn probe: {:?}", spawn);
    let rd = Vec3::new(0.0, -1.0, 0.0);
    let hit = colliders
        .iter()
        .filter(|c| !c.trig)
        .any(|c| c.ray(spawn + Vec3::Y * 2.0, rd).is_some());
    println!("ground under spawn: {}", hit);
    assert!(hit);

    let cxmin = colliders.iter().map(|c| c.c.x).fold(f32::MAX, f32::min);
    let cxmax = colliders.iter().map(|c| c.c.x).fold(f32::MIN, f32::max);
    println!(
        "colliders x[{:.1} {:.1}] vs scene x[{:.1} {:.1}]",
        cxmin, cxmax, xmin, xmax
    );
    println!("ASSET TEST PASSED");
}

fn probe_spawn(colliders: &[Collider]) -> Vec3 {
    let cands = [
        (0.0, 0.0),
        (10.0, 0.0),
        (-10.0, 0.0),
        (0.0, 10.0),
        (0.0, -10.0),
        (20.0, 0.0),
        (-20.0, 0.0),
        (0.0, 20.0),
        (0.0, -20.0),
    ];
    for (x, z) in cands {
        let ro = Vec3::new(x, 60.0, z);
        let rd = Vec3::new(0.0, -1.0, 0.0);
        let mut best: Option<(f32, Vec3)> = None;
        for c in colliders {
            if c.trig {
                continue;
            }
            if let Some((t, n)) = c.ray(ro, rd) {
                if n.y > 0.6 && best.map_or(true, |(bt, _)| t > bt) {
                    best = Some((t, n));
                }
            }
        }
        if let Some((t, _)) = best {
            let y = 60.0 - t;
            if y > -5.0 && y < 30.0 {
                let head = Vec3::new(x, y + 1.6, z);
                let blocked = colliders.iter().any(|c| !c.trig && c.contains(head, 0.3));
                if !blocked {
                    return Vec3::new(x, y, z);
                }
            }
        }
    }
    Vec3::new(0.0, 5.0, 0.0)
}
