//! The vocabulary: one canonical English key, any number of spellings.
//!
//! This is the whole localization story. The parser never compares a raw word;
//! it compares the key this table returns. Adding a language is adding a string.

/// Canonical key first, then every spelling that maps onto it.
///
/// Adding a word:
/// 1. The first alias **must** be the English one — that is what we generate.
/// 2. A spelling may belong to exactly one key. Two keys claiming the same
///    spelling is a bug the test suite catches.
pub const VOCAB: &[(&str, &[&str])] = &[
    // ---- scene structure ----
    (
        "scene",
        &["scene", "场景", "シーン", "escena", "szene", "scène"],
    ),
    (
        "window",
        &["window", "窗口", "ウインドウ", "ventana", "fenster"],
    ),
    (
        "background",
        &[
            "background",
            "colour",
            "color",
            "背景",
            "背景色",
            "fondo",
            "hintergrund",
        ],
    ),
    ("thing", &["thing", "东西", "对象", "モノ", "cosa", "ding"]),
    ("rule", &["rule", "规则", "ルール", "regla", "regel"]),
    ("when", &["when", "当", "如果", "とき", "cuando", "wenn"]),
    ("rust", &["rust", "原生", "ネイティブ"]),
    // ---- parts of a thing ----
    ("at", &["at", "放", "放在", "位置", "に"]),
    ("moves", &["moves", "会动", "移动", "うごく"]),
    ("falls", &["falls", "会掉", "重力", "おちる", "cae"]),
    ("square", &["square", "是方块", "方块", "四角", "cuadrado"]),
    (
        "player",
        &["player", "是玩家", "玩家", "プレイヤー", "jugador"],
    ),
    (
        "static",
        &["static", "ground", "不会动", "固定", "静止", "fijo"],
    ),
    ("spins", &["spins", "会转", "旋转", "回る", "gira"]),
    (
        "edible",
        &["edible", "能吃", "可吃", "たべられる", "comestible"],
    ),
    ("text", &["text", "是文字", "文字", "テキスト", "texto"]),
    // ---- conditions ----
    ("always", &["always", "总是", "一直", "いつも", "siempre"]),
    ("hold", &["hold", "按住", "押す", "mantener"]),
    ("release", &["release", "松开", "離す", "soltar"]),
    ("press", &["press", "按下", "押した", "pulsar"]),
    ("grounded", &["grounded", "站在地上", "着地", "en-suelo"]),
    ("hits", &["hits", "碰到", "当たる", "toca"]),
    (
        "offscreen",
        &["offscreen", "掉出屏幕", "掉出世界", "画面外", "fuera"],
    ),
    ("and", &["and", "且", "并且", "而且", "かつ", "y"]),
    ("or", &["or", "或", "或者", "または", "o"]),
    // ---- actions ----
    ("speed", &["speed", "速度", "速さ", "velocidad"]),
    ("jump", &["jump", "往上跳", "跳", "ジャンプ", "saltar"]),
    ("vanish", &["vanish", "消失", "消える", "desaparecer"]),
    (
        "respawn",
        &["respawn", "回到", "重生", "復帰", "reaparecer"],
    ),
    ("say", &["say", "说", "言う", "decir"]),
    ("score", &["score", "分数", "点", "スコア", "puntos"]),
    // ---- keys ----
    ("left", &["left", "←", "a", "左"]),
    ("right", &["right", "→", "d", "右"]),
    ("up", &["up", "↑", "w", "上"]),
    ("down", &["down", "↓", "s", "下"]),
    ("space", &["space", "空格", "スペース"]),
    ("enter", &["enter", "回车", "エンター"]),
    // ---- warp (node graph) ----
    ("warp", &["warp", "graph", "图形", "节点图"]),
    ("node", &["node", "节点", "ノード"]),
    ("do", &["do", "做", "する"]),
    ("link", &["link", "连", "连接", "つなぐ"]),
    // ---- star (timeline) ----
    ("star", &["star", "timeline", "星轨", "时间轴"]),
    ("axis", &["axis", "轴", "じく"]),
    ("segment", &["segment", "段", "片段", "区間"]),
    ("use", &["use", "用", "使用", "つかう"]),
];

/// Every spelling we know, for "did you mean" suggestions.
pub fn all_spellings() -> impl Iterator<Item = &'static str> {
    VOCAB
        .iter()
        .flat_map(|(_, aliases)| aliases.iter().copied())
}

/// Every canonical key.
pub fn all_keys() -> impl Iterator<Item = &'static str> {
    VOCAB.iter().map(|(key, _)| *key)
}

/// What a word means, whatever language it was written in.
///
/// Unknown words come back unchanged, so the caller can report them in the
/// user's own spelling instead of ours.
pub fn canon(word: &str) -> &str {
    let word = word.trim();
    for (key, aliases) in VOCAB {
        if aliases.contains(&word) {
            return key;
        }
    }
    word
}

pub fn is_key_word(word: &str) -> bool {
    all_keys().any(|k| k == canon(word))
}
