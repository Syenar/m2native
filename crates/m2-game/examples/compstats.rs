use std::collections::BTreeMap;
fn main() {
    let game = m2_vfs::Vfs::find_install(&std::env::current_dir().unwrap()).unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
    let vfs = m2_vfs::Vfs::mount_install(&game, m2_vfs::Edition::Expansion(3)).unwrap();
    let r = m2_def::load_all(&vfs).unwrap();
    let mut comps: BTreeMap<String, usize> = BTreeMap::new();
    let mut ex: BTreeMap<String, String> = BTreeMap::new();
    for d in &r.defs {
        for n in &d.nodes {
            *comps.entry(n.name.clone()).or_default() += 1;
            ex.entry(n.name.clone()).or_insert(d.path.clone());
        }
    }
    for (k, v) in &comps {
        println!("{v:6} {k:40} {}", ex[k]);
    }
    println!("defs {} failed {}", r.defs.len(), r.failed.len());
}
