fn canonical_flag_key(flag: &str) -> &str {
    match flag {
        "--ctx-size" | "-c" => "-c",
        "--model" | "-m" => "-m",
        "--gpu-layers" | "--n-gpu-layers" | "-ngl" => "-ngl",
        "--flash-attn" | "-fa" => "-fa",
        "--parallel" | "-np" => "-np",
        "--cache-type-k" | "-ctk" => "-ctk",
        "--cache-type-v" | "-ctv" => "-ctv",
        other => other,
    }
}

fn is_standalone_bool_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--jinja"
            | "--metrics"
            | "--no-reasoning-preserve"
            | "--mlock"
            | "--no-mmap"
            | "--cont-batching"
            | "--no-cont-batching"
            | "--webui"
            | "--no-webui"
    )
}

fn flag_name(tok: &str) -> &str {
    tok.split_once('=').map(|(name, _)| name).unwrap_or(tok)
}

pub fn remove_flag(pairs: &mut Vec<(String, Option<String>)>, flag: &str) {
    let target = canonical_flag_key(flag);
    pairs.retain(|(f, _)| canonical_flag_key(flag_name(f)) != target);
}

pub fn append_dedup_layer(pairs: &mut Vec<(String, Option<String>)>, tokens: &[String]) {
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        let (flag, val) = if tok.starts_with('-') {
            if tok.contains('=') {
                i += 1;
                (tok.clone(), None)
            } else if !is_standalone_bool_flag(tok)
                && i + 1 < tokens.len()
                && !tokens[i + 1].starts_with('-')
            {
                let v = tokens[i + 1].clone();
                i += 2;
                (tok.clone(), Some(v))
            } else {
                i += 1;
                (tok.clone(), None)
            }
        } else {
            i += 1;
            (tok.clone(), None)
        };

        let key = canonical_flag_key(flag_name(&flag));
        if matches!(
            key,
            "--tools" | "--tools-runtime" | "-m" | "-c"
                | "-ngl"
                | "-fa"
                | "-np"
                | "-ctk"
                | "-ctv"
                | "--load-mode"
                | "--lazy-mode"
                | "--spec-type"
                | "--spec-draft-n-max"
                | "--temp"
                | "--top-p"
                | "--top-k"
                | "--min-p"
                | "--repeat-penalty"
                | "--mmproj"
                | "--host"
                | "--port"
                | "--alias"
                | "--api-key"
                | "--lora"
                | "--slot-save-path"
        ) || is_standalone_bool_flag(key)
        {
            pairs.retain(|(f, _)| canonical_flag_key(flag_name(f)) != key);
        }
        pairs.push((flag, val));
    }
}

/// llama.cpp cannot initialize a quantized V cache without flash attention.
/// Apply after all overrides so launch, command preview and memory estimates agree.
pub fn ensure_compatible_v_cache(pairs: &mut [(String, Option<String>)]) {
    let value = |key: &str| {
        pairs.iter().find_map(|(flag, val)| {
            if canonical_flag_key(flag_name(flag)) != key {
                return None;
            }
            val.as_deref().or_else(|| flag.split_once('=').map(|(_, v)| v))
        })
    };
    if value("-fa") != Some("off") || !value("-ctv").is_some_and(|v| {
        v.starts_with('q') || v.starts_with("iq")
    }) {
        return;
    }
    if let Some(pair) = pairs.iter_mut().find(|(flag, _)| canonical_flag_key(flag_name(flag)) == "-ctv") {
        *pair = ("-ctv".into(), Some("f16".into()));
    }
}

#[test]
fn v_cache_uses_effective_flash_setting() {
    for (layer, expected) in [
        ("--flash-attn=off --cache-type-v=q4_0", "f16"),
        ("-fa off -ctv q8_0", "f16"),
        ("-fa off -ctv bf16", "bf16"),
        ("-fa off --flash-attn on -ctv q8_0", "q8_0"),
    ] {
        let mut pairs = Vec::new();
        append_dedup_layer(&mut pairs, &layer.split_whitespace().map(String::from).collect::<Vec<_>>());
        ensure_compatible_v_cache(&mut pairs);
        assert_eq!(pairs.last().unwrap().1.as_deref(), Some(expected));
    }
}

#[test]
fn preserves_custom() {
    let mut p = vec![];
    for layer in ["--x a --temp 1 --x b -fa on", "--temp 0.3 --flash-attn off"] {
        append_dedup_layer(
            &mut p,
            &layer
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(p.len(), 4);
    assert_eq!(p[2].1.as_deref(), Some("0.3"));
    assert_eq!(p[3].1.as_deref(), Some("off"));
}

#[test]
fn dedup_and_remove_handle_equals_form() {
    let mut p = vec![];
    append_dedup_layer(
        &mut p,
        &[
            "--slot-save-path=C:\\evil".into(),
            "--temp=0.5".into(),
            "--slot-save-path".into(),
            "C:\\other".into(),
        ],
    );
    assert_eq!(p.len(), 2);
    remove_flag(&mut p, "--slot-save-path");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].0, "--temp=0.5");
}
