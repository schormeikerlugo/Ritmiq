use std::{collections::BTreeMap, env, fs, path::PathBuf};

// Keep the shared source of truth. GTK uses px for the web app's 16px root rem.
fn declarations(css: &str) -> BTreeMap<&str, String> {
    let mut vars = BTreeMap::new();
    for line in css.lines().map(str::trim).filter(|s| s.starts_with("--")) {
        let (key, value) = line.split_once(':').unwrap();
        if key.starts_with("--safe-") || key == "--top-blur-gap" {
            continue;
        }
        let value = value.split(';').next().unwrap().trim();
        let native = match key {
            "--font-sans" => "\"Inter\", sans-serif".into(),
            "--font-mono" => "\"JetBrains Mono\", monospace".into(),
            _ => match value.strip_suffix("rem") {
                Some(n) => format!("{}px", n.parse::<f32>().unwrap() * 16.0),
                None => value.to_owned(),
            },
        };
        // Keep the base height; the compact media query is handled by Layout.
        vars.entry(key).or_insert(native);
    }
    vars
}

fn main() {
    // Load only the two public client settings. Never embed a server .env.
    let public = "../desktop/build/desktop-public.env";
    println!("cargo:rerun-if-changed={public}");
    let config = fs::read_to_string(public).unwrap_or_default();
    for key in ["VITE_SUPABASE_URL", "VITE_SUPABASE_ANON_KEY"] {
        println!("cargo:rerun-if-env-changed={key}");
        let value = env::var(key)
            .ok()
            .or_else(|| {
                config
                    .lines()
                    .find_map(|line| line.strip_prefix(&format!("{key}=")).map(str::to_owned))
            })
            .unwrap_or_default();
        assert!(
            !value.contains(['\r', '\n']),
            "Configuración de cliente inválida"
        );
        if key.ends_with("KEY") && !value.is_empty() {
            assert!(
                value.starts_with("sb_publishable_"),
                "Se requiere una clave publicable"
            );
        }
        println!("cargo:rustc-env={key}={value}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = "../../packages/ui/src/styles/tokens.css";
    println!("cargo:rerun-if-changed={source}");
    let css = fs::read_to_string(source).unwrap();
    let (base, light) = css.split_once(":root[data-theme='light'] {").unwrap();
    let base = declarations(base);
    let light = declarations(light.split_once('}').unwrap().0);
    let mut result = String::new();
    for (selector, vars) in [(".ritmiq", &base), (".ritmiq.light", &light)] {
        result.push_str(&format!("{selector} {{\n"));
        for (k, v) in vars {
            result.push_str(&format!("  {k}: {v};\n"));
        }
        result.push_str("}\n");
    }
    fs::write(out.join("tokens.css"), result).unwrap();
    let mut layout = String::new();
    for (name, var) in [
        ("SIDEBAR", "--layout-sidebar-w"),
        ("TOPBAR", "--layout-topbar-h"),
        ("PLAYER", "--layout-player-h"),
        ("GAP", "--space-2"),
        ("INSET", "--space-5"),
    ] {
        let px = base[var]
            .strip_suffix("px")
            .unwrap()
            .parse::<i32>()
            .unwrap();
        layout.push_str(&format!("pub const {name}: i32 = {px};\n"));
    }
    fs::write(out.join("layout.rs"), layout).unwrap();

    println!("cargo:rerun-if-changed=assets/icons");
    let mut icons = fs::read_dir("assets/icons")
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|file| file.strip_suffix(".svg").map(str::to_owned))
        .collect::<Vec<_>>();
    icons.sort();
    let mut code = format!(
        "#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]\npub enum Icon {{ {} }}\nimpl Icon {{\n",
        icons.join(",")
    );
    code.push_str("pub const ALL: &[Self] = &[");
    for name in &icons {
        code.push_str(&format!("Self::{name},"));
    }
    code.push_str("];\nfn svg(self) -> &'static str { match self {\n");
    for name in &icons {
        code.push_str(&format!(
            "Self::{name} => include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/icons/{name}.svg\")),\n"
        ));
    }
    code.push_str("} }\n}\n");
    fs::write(out.join("icons.rs"), code).unwrap();
}
