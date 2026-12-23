//! Real saves of the original game. Set `M2_ORIG_SAVE` to one or more save
//! folders (`...\profiles\0\saves\singles\save0`, joined by `;`); the key
//! seed is read from the install's Majesty2.exe (`M2_GAME`, default the
//! Steam Collection path). Skipped when either is missing. Saves are not
//! committed: make them with tools/oracle/quicksave.js.

use m2_origsave::{cipher, fogmap::FogMaps, OrigSave};

fn seed() -> Option<cipher::KeySeed> {
    let game = std::env::var("M2_GAME").unwrap_or_else(|_| r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".into());
    let exe = std::fs::read(std::path::Path::new(&game).join("Majesty2.exe")).ok()?;
    let s = cipher::KeySeed::from_exe(&exe);
    assert!(s.is_some(), "the key seed was not found in {game}\\Majesty2.exe");
    s
}

#[test]
fn real_saves_decrypt_parse_and_reencrypt() {
    let Ok(dirs) = std::env::var("M2_ORIG_SAVE") else {
        eprintln!("M2_ORIG_SAVE not set: skipping");
        return;
    };
    let Some(seed) = seed() else {
        eprintln!("no Majesty2.exe: skipping");
        return;
    };
    for dir in dirs.split(';').filter(|d| !d.is_empty()) {
        let dir = std::path::Path::new(dir);
        let s = OrigSave::open(dir, &seed).unwrap_or_else(|e| panic!("{}: {e:#}", dir.display()));
        assert!(s.info.map_dir().is_some(), "{}: origin {:?}", dir.display(), s.info.origin);
        assert!(s.quant().is_some_and(|q| q > 0), "{}: no quant_control", dir.display());
        assert!(OrigSave::block(&s.mission, "kingdoms").is_some());
        assert!(OrigSave::block(&s.mission, "days_counter").is_some());
        assert!(s.mission.nodes().filter(|n| n.name == "entity").count() > 100);
        // The writer 0x72f3e0 again: the same bytes, except the stray
        // bytes after the padding in the last block.
        for name in ["map.sav", "mission.sav", "state.sav"] {
            let raw = std::fs::read(dir.join(name)).unwrap();
            let text = cipher::read_layer(&seed, name, &raw).unwrap();
            let again = cipher::write_layer(&seed, name, &text);
            assert_eq!(again.len(), raw.len(), "{name}: length");
            let n = raw.len() - 16;
            assert!(again[..n] == raw[..n], "{name}: re-encrypted bytes differ");
        }
        // The explored maps: one plane per kingdom of the kingdoms block,
        // written back bit for bit.
        let fog = s.fog.as_ref().expect("kingdoms.fogmap.tga");
        let kingdoms = OrigSave::block(&s.mission, "kingdoms").unwrap().children().filter(|c| c.name == "kingdom").count();
        assert_eq!(fog.kingdoms(), kingdoms);
        let cells: Vec<Vec<u8>> = (0..fog.kingdoms()).map(|k| fog.cells(k).unwrap()).collect();
        assert_eq!(FogMaps::write(&cells), std::fs::read(dir.join("kingdoms.fogmap.tga")).unwrap());
        eprintln!(
            "{}: {} day {}, quant {}, {} mission nodes",
            dir.display(),
            s.info.name,
            s.info.day,
            s.quant().unwrap(),
            s.mission.node_count()
        );
    }
}
