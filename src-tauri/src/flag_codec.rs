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

pub fn append_dedup_layer(pairs: &mut Vec<(String, Option<String>)>, tokens: &[String]) {
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        let (flag, val) = if tok.starts_with('-') {
            if !is_standalone_bool_flag(tok)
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

        let key = canonical_flag_key(&flag);
        if matches!(
            key,
            "-m" | "-c"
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
            if let Some(pos) = pairs.iter().position(|(f, _)| canonical_flag_key(f) == key) {
                pairs.remove(pos);
            }
        }
        pairs.push((flag, val));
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
