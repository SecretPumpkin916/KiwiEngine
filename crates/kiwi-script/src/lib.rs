//! # kiwi-script —— 三种东西，一个出口
//!
//! Kiwi 里能写游戏的入口有三个，但它们最后都变成同一份 Rust：
//!
//! | 文件 | 谁在用 | 长什么样 |
//! |---|---|---|
//! | `.kiwi` | 喜欢打字的人 | 人话脚本，注释用 `//` |
//! | `.kiwiwarp` | 喜欢连线的人 | 图形编程，节点 + 连接 |
//! | `.kiwistar` | 喜欢摆时间轴的人 | 流程图 + 中间一条时间轴 |
//!
//! 三者编译出来的都是 `kiwi_core` 的 `规则表` —— 所以它们可以混着用，
//! 一个游戏里既能手写规则，也能拖着节点加两条。
//!
//! ## 为什么注释是 `//` 而不是 `#`
//!
//! 因为 `#` 留给颜色。`#5B7CFA` 是蓝，不能当注释切掉。
//! 顺便，`//` 本来就是 Rust 的注释，这也算"保留 Rust 语法"的一部分。

use std::collections::HashMap;
use std::fmt::Write as _;

// ============================================================
// 出错时说清在哪一行
// ============================================================

#[derive(Debug, Clone)]
pub struct 错误 {
    pub 行号: usize,
    pub 内容: String,
    pub 原因: String,
}

impl std::fmt::Display for 错误 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "第 {} 行「{}」：{}", self.行号, self.内容, self.原因)
    }
}

impl std::error::Error for 错误 {}

type 结果<T> = Result<T, 错误>;

fn 错(行号: usize, 内容: &str, 原因: impl Into<String>) -> 错误 {
    错误 {
        行号,
        内容: 内容.trim().to_string(),
        原因: 原因.into(),
    }
}

// ============================================================
// 中间表示
// ============================================================

#[derive(Debug, Clone, Default)]
pub struct 东西 {
    pub 名: String,
    pub x: f32,
    pub y: f32,
    pub 会动: Option<f32>,
    pub 会掉: Option<f32>,
    pub 方块: Option<(f32, f32, String)>,
    pub 是玩家: bool,
    pub 不会动: bool,
    pub 会转: bool,
    pub 能吃: bool,
    pub 文字: Option<String>,
}

#[derive(Debug, Clone)]
pub struct 场景 {
    pub 名: String,
    pub 宽: f32,
    pub 高: f32,
    pub 背景: String,
    pub 东西们: Vec<东西>,
    pub 规则们: Vec<规则>,
    pub 原生: Vec<String>,
}

impl Default for 场景 {
    fn default() -> Self {
        Self {
            名: "未命名".into(),
            宽: 960.0,
            高: 540.0,
            背景: "#F2F5FB".into(),
            东西们: Vec::new(),
            规则们: Vec::new(),
            原生: Vec::new(),
        }
    }
}

/// 条件。字符串是「东西」的名字。
#[derive(Debug, Clone)]
pub enum 条件 {
    总是,
    按住(String),
    松开(String),
    按下(String),
    站在地上(String),
    碰到(String, String),
    掉出屏幕(String),
    在时间(f32, f32),
    并且(Box<条件>, Box<条件>),
}

/// 动作。
#[derive(Debug, Clone)]
pub enum 动作 {
    设速度(String, f32),
    往上跳(String, f32),
    消失(String),
    加分(u32),
    说(String),
    回到(String, f32, f32),
}

#[derive(Debug, Clone)]
pub struct 规则 {
    pub 名: String,
    pub 当: 条件,
    pub 就: Vec<动作>,
}

// ============================================================
// 一场编译的总和
// ============================================================

#[derive(Debug, Default)]
pub struct 工程 {
    pub 场景: 场景,
    /// 图形编程模块：名字 → 规则
    pub 图形: HashMap<String, Vec<规则>>,
    /// 星轨：名字 → (总时长, 片段)
    pub 星轨: HashMap<String, (f32, Vec<片段>)>,
}

#[derive(Debug, Clone)]
pub struct 片段 {
    pub 开始: f32,
    pub 结束: f32,
    pub 用: String,
}

// ============================================================
// 读 .kiwi
// ============================================================

pub fn 读脚本(源: &str, 工程: &mut 工程) -> 结果<()> {
    let mut 当前东西: Option<usize> = None;
    let mut 当前规则名 = String::new();
    let mut 在原生块 = false;
    let mut 原生缓冲 = String::new();

    for (i, 原始) in 源.lines().enumerate() {
        let 行号 = i + 1;
        let 去空白 = 去注释(原始);
        let 行 = 去空白.trim();

        // ---- rust { ... } 原样透传 ----
        if 在原生块 {
            if 行 == "}" {
                工程.场景.原生.push(原生缓冲.trim_end().to_string());
                原生缓冲.clear();
                在原生块 = false;
            } else {
                原生缓冲.push_str(原始);
                原生缓冲.push('\n');
            }
            continue;
        }

        if 行.is_empty() {
            continue;
        }

        if 行 == "rust {" {
            在原生块 = true;
            continue;
        }

        // ---- 取第一段当指令 ----
        let (指令, 其余) = 切(行);
        match 指令 {
            "场景" => {
                工程.场景.名 = 取引号(其余).unwrap_or_else(|| "未命名".into());
            }
            "窗口" => {
                let (w, h) = 取两数(其余).ok_or_else(|| 错(行号, 行, "窗口要写成「窗口 960 × 540」"))?;
                工程.场景.宽 = w;
                工程.场景.高 = h;
            }
            "背景" => {
                工程.场景.背景 = 其余.trim().to_string();
            }
            "东西" => {
                // 东西 玩家 放 (100, 100)
                let (名, 尾) = 切(其余);
                let (x, y) = 取位置(尾).ok_or_else(|| 错(行号, 行, "写成「东西 玩家 放 (100, 100)」"))?;
                工程.场景.东西们.push(东西 {
                    名: 名.to_string(),
                    x,
                    y,
                    ..Default::default()
                });
                当前东西 = Some(工程.场景.东西们.len() - 1);
            }
            "会动" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.会动 = Some(取数(其余, 行号, 行)?),
            "会掉" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.会掉 = Some(取数(其余, 行号, 行)?),
            "是方块" => {
                // 是方块 32 × 32 #5B7CFA
                let 段: Vec<&str> = 其余.split_whitespace().collect();
                if 段.len() < 3 {
                    return Err(错(行号, 行, "写成「是方块 32 × 32 #5B7CFA」"));
                }
                let w = 段[0].parse::<f32>().map_err(|_| 错(行号, 行, "宽度得是数字"))?;
                let h = 段[2].parse::<f32>().map_err(|_| 错(行号, 行, "高度得是数字"))?;
                let 色 = 段.get(3).copied().unwrap_or("#FFFFFF").to_string();
                取东西(&mut 工程.场景, &当前东西, 行号, 行)?.方块 = Some((w, h, 色));
            }
            "是玩家" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.是玩家 = true,
            "不会动" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.不会动 = true,
            "会转" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.会转 = true,
            "能吃" => 取东西(&mut 工程.场景, &当前东西, 行号, 行)?.能吃 = true,
            "是文字" => {
                取东西(&mut 工程.场景, &当前东西, 行号, 行)?.文字 = Some(取引号(其余).unwrap_or_default())
            }
            "规则" => {
                当前规则名 = 取引号(其余).unwrap_or_else(|| "规则".into());
            }
            "当" => {
                // 当 按住 ← → 玩家.速度 = -200
                let (前提, 后果) = 切箭头(其余).ok_or_else(|| 错(行号, 行, "缺一个 →"))?;
                let 条件 = 解析条件(前提.trim(), 行号, 行)?;
                let 就 = 解析动作们(后果.trim(), 行号, 行)?;
                工程.场景.规则们.push(规则 {
                    名: if 当前规则名.is_empty() {
                        "规则".into()
                    } else {
                        当前规则名.clone()
                    },
                    当: 条件,
                    就,
                });
            }
            _ => return Err(错(行号, 行, format!("不认识的指令「{指令}」"))),
        }
    }

    Ok(())
}

/// 拿「当前东西」的可变引用。
fn 取东西<'a>(场景: &'a mut 场景, 槽: &Option<usize>, 行号: usize, 行: &str) -> 结果<&'a mut 东西> {
    match 槽 {
        Some(i) => Ok(&mut 场景.东西们[*i]),
        None => Err(错(行号, 行, "这行得写在某个「东西」下面")),
    }
}

// ============================================================
// 小工具
// ============================================================

/// 去掉 `//` 之后的内容。注意 `#` 是颜色，不能动。
fn 去注释(行: &str) -> &str {
    // 只认行首或空白后的 //
    let bytes = 行.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'/' {
            return & 行[..i];
        }
        i += 1;
    }
    行
}

/// 切出第一个词和剩下的部分。
fn 切(s: &str) -> (&str, &str) {
    let s = s.trim();
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim()),
        None => (s, ""),
    }
}

/// 按 `→` 或 `->` 切两半。
///
/// 取**最右**一个，因为「按住 →」里的那个 `→` 是方向键，不是分隔符。
fn 切箭头(s: &str) -> Option<(&str, &str)> {
    let 甲 = s.rfind('→').map(|i| (i, '→'.len_utf8()));
    let 乙 = s.rfind("->").map(|i| (i, 2));
    let (i, n) = match (甲, 乙) {
        (Some(a), Some(b)) => {
            if a.0 > b.0 {
                a
            } else {
                b
            }
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    Some((&s[..i], &s[i + n..]))
}

fn 取引号(s: &str) -> Option<String> {
    let s = s.trim();
    for (开, 闭) in [('「', '」'), ('"', '"'), ('\'', '\'')] {
        if let Some(a) = s.find(开) {
            let 内容 = &s[a + 开.len_utf8()..];
            if let Some(b) = 内容.find(闭) {
                return Some(内容[..b].to_string());
            }
        }
    }
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn 取两数(s: &str) -> Option<(f32, f32)> {
    let 数字: Vec<f32> = s
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect();
    if 数字.len() >= 2 {
        Some((数字[0], 数字[1]))
    } else {
        None
    }
}

fn 取位置(s: &str) -> Option<(f32, f32)> {
    let a = s.find('(')?;
    let b = s.find(')')?;
    取两数(&s[a..b])
}

fn 取数(s: &str, 行号: usize, 行: &str) -> 结果<f32> {
    s.trim()
        .split_whitespace()
        .next()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| 错(行号, 行, "这里要一个数字"))
}

// ============================================================
// 解析条件
// ============================================================

fn 解析条件(s: &str, 行号: usize, 行: &str) -> 结果<条件> {
    let s = s.trim();
    if s == "总是" || s == "一直" {
        return Ok(条件::总是);
    }
    if s == "掉出屏幕" || s == "掉出世界" {
        return Ok(条件::掉出屏幕("玩家".into()));
    }
    if s == "站在地上" {
        return Ok(条件::站在地上("玩家".into()));
    }

    let (头, 尾) = 切(s);
    match 头 {
        "按住" => Ok(条件::按住(键名(尾))),
        "松开" => Ok(条件::松开(键名(尾))),
        "按下" => Ok(条件::按下(键名(尾))),
        "碰到" => Ok(条件::碰到("玩家".into(), 尾.trim().to_string())),
        _ => {
            // 玩家.站在地上 / 玩家.碰到 金币
            if let Some((谁, 什么)) = s.split_once('.') {
                let 什么 = 什么.trim();
                let (动, 宾) = 切(什么);
                match 动 {
                    "站在地上" => Ok(条件::站在地上(谁.trim().to_string())),
                    "碰到" => Ok(条件::碰到(谁.trim().into(), 宾.trim().into())),
                    "掉出屏幕" => Ok(条件::掉出屏幕(谁.trim().to_string())),
                    _ => Err(错(行号, 行, format!("不认识的判断「{动}」"))),
                }
            } else {
                Err(错(行号, 行, format!("不认识的判断「{s}」")))
            }
        }
    }
}

fn 键名(s: &str) -> String {
    let s = s.trim();
    match s {
        "←" | "a" | "A" | "左" => "左".into(),
        "→" | "d" | "D" | "右" => "右".into(),
        "↑" | "w" | "W" | "上" => "上".into(),
        "↓" | "s" | "S" | "下" => "下".into(),
        "空格" | "space" | " " => "空格".into(),
        "回车" | "enter" => "回车".into(),
        _ => s.to_string(),
    }
}

// ============================================================
// 解析动作
// ============================================================

/// 一行里可以写好几件事，用逗号隔开：
/// `→ 金币.消失, 分数 + 1, 说 "叮"`
fn 解析动作们(s: &str, 行号: usize, 行: &str) -> 结果<Vec<动作>> {
    let mut out = Vec::new();
    for 段 in 切逗号(s) {
        let 段 = 段.trim();
        if 段.is_empty() {
            continue;
        }
        out.push(解析动作(段, 行号, 行)?);
    }
    if out.is_empty() {
        return Err(错(行号, 行, "→ 后面得写点什么"));
    }
    Ok(out)
}

/// 按逗号切，但不切括号里和引号里的 —— `(100, 100)` 是一整个。
fn 切逗号(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut 括号 = 0i32;
    let mut 引号 = false;
    for c in s.chars() {
        match c {
            '"' | '「' | '」' => {
                引号 = !引号;
                buf.push(c);
            }
            '(' | '（' if !引号 => {
                括号 += 1;
                buf.push(c);
            }
            ')' | '）' if !引号 => {
                括号 -= 1;
                buf.push(c);
            }
            ',' | '，' if 括号 == 0 && !引号 => {
                out.push(buf.clone());
                buf.clear();
            }
            _ => buf.push(c),
        }
    }
    if !buf.trim().is_empty() {
        out.push(buf);
    }
    out
}

fn 解析动作(s: &str, 行号: usize, 行: &str) -> 结果<动作> {
    let s = s.trim();

    if let Some(话) = s.strip_prefix("说 ") {
        return Ok(动作::说(取引号(话).unwrap_or_else(|| 话.trim().into())));
    }
    if let Some(尾) = s.strip_prefix("分数 +").or_else(|| s.strip_prefix("分数+")) {
        let n = 尾.trim().parse::<u32>().map_err(|_| 错(行号, 行, "加分得是整数"))?;
        return Ok(动作::加分(n));
    }

    // 玩家.速度 = -200
    if let Some((左, 右)) = s.split_once('=') {
        let (谁, 什么) = 左.trim().split_once('.').ok_or_else(|| {
            错(行号, 行, "赋值要写成「玩家.速度 = 200」")
        })?;
        if 什么.trim() != "速度" {
            return Err(错(行号, 行, format!("只能设「速度」，不认「{}」", 什么.trim())));
        }
        let v: f32 = 右.trim().parse().map_err(|_| 错(行号, 行, "速度得是数字"))?;
        return Ok(动作::设速度(谁.trim().into(), v));
    }

    // 玩家.往上跳 520 / 金币.消失 / 玩家.回到 (100, 100)
    if let Some((谁, 什么)) = s.split_once('.') {
        let (动, 宾) = 切(什么.trim());
        return match 动 {
            "消失" => Ok(动作::消失(谁.trim().into())),
            "往上跳" => Ok(动作::往上跳(谁.trim().into(), 取数(宾, 行号, 行)?)),
            "回到" => {
                let (x, y) = 取位置(宾).ok_or_else(|| 错(行号, 行, "写成「玩家.回到 (100, 100)」"))?;
                Ok(动作::回到(谁.trim().into(), x, y))
            }
            _ => Err(错(行号, 行, format!("不认识的动作「{动}」"))),
        };
    }

    Err(错(行号, 行, format!("不认识的动作「{s}」")))
}

// ============================================================
// 读 .kiwiwarp（图形编程）
// ============================================================

/// ```text
/// warp 「跳跃」
///   节点 起跳 当 按下 空格        @ 120 80
///   节点 上跳 做 玩家.往上跳 520  @ 380 80
///   连 起跳 → 上跳
/// ```
pub fn 读图形(源: &str, 工程: &mut 工程) -> 结果<()> {
    let mut 当前名 = String::new();
    let mut 节点: HashMap<String, (bool, String)> = HashMap::new(); // 名 → (是不是条件, 内容)
    let mut 边: Vec<(String, String)> = Vec::new();

    for (i, 原始) in 源.lines().enumerate() {
        let 行号 = i + 1;
        let 行 = 去注释(原始).trim();
        if 行.is_empty() {
            continue;
        }
        let (指令, 其余) = 切(行);
        match 指令 {
            "warp" => 当前名 = 取引号(其余).unwrap_or_else(|| "未命名".into()),
            "节点" => {
                // 节点 名 当/做 内容 @ x y
                let (名, 尾) = 切(其余);
                let 尾 = 尾.split('@').next().unwrap_or(尾).trim();
                let (类, 内容) = 切(尾);
                match 类 {
                    "当" => {
                        节点.insert(名.into(), (true, 内容.to_string()));
                    }
                    "做" => {
                        节点.insert(名.into(), (false, 内容.to_string()));
                    }
                    _ => return Err(错(行号, 行, "节点要么是「当 …」要么是「做 …」")),
                }
            }
            "连" => {
                let (a, b) = 切箭头(其余).ok_or_else(|| 错(行号, 行, "连接要有 →"))?;
                边.push((a.trim().into(), b.trim().into()));
            }
            _ => return Err(错(行号, 行, format!(".kiwiwarp 里不认「{指令}」"))),
        }
    }

    // 沿着边把条件后面的动作串起来
    let mut 条件文本: Option<&String> = None;
    for (是不是条件, 内容) in 节点.values() {
        if *是不是条件 {
            条件文本 = Some(内容);
            break;
        }
    }
    let 条件 = match 条件文本 {
        Some(c) => 解析条件(c, 0, c)?,
        None => 条件::总是,
    };

    let mut 就 = Vec::new();
    for (_, 谁) in &边 {
        if let Some((是不是条件, 内容)) = 节点.get(谁.as_str()) {
            if !*是不是条件 {
                就.push(解析动作(内容, 0, 内容)?);
            }
        }
    }

    工程.图形.insert(
        当前名.clone(),
        vec![规则 {
            名: 当前名,
            当: 条件,
            就,
        }],
    );
    Ok(())
}

// ============================================================
// 读 .kiwistar（流程图 + 时间轴）
// ============================================================

/// ```text
/// 星轨 「第一关」
///   轴 0 12
///   段 0 2 用 「跳跃」
///   段 2 5 用 「走动」
/// ```
pub fn 读星轨(源: &str, 工程: &mut 工程) -> 结果<()> {
    let mut 当前名 = String::new();
    let mut 时长 = 10.0f32;
    let mut 段们: Vec<片段> = Vec::new();

    for (i, 原始) in 源.lines().enumerate() {
        let 行号 = i + 1;
        let 行 = 去注释(原始).trim();
        if 行.is_empty() {
            continue;
        }
        let (指令, 其余) = 切(行);
        match 指令 {
            "星轨" => 当前名 = 取引号(其余).unwrap_or_else(|| "未命名".into()),
            "轴" => {
                if let Some((a, b)) = 取两数(其余) {
                    let _ = a;
                    时长 = b;
                }
            }
            "段" => {
                // 段 0 2 用 「跳跃」
                let 段: Vec<&str> = 其余.split_whitespace().collect();
                if 段.len() < 4 || 段[2] != "用" {
                    return Err(错(行号, 行, "段要写成「段 0 2 用 「跳跃」」"));
                }
                let 开始 = 段[0]
                    .parse::<f32>()
                    .map_err(|_| 错(行号, 行, "段的起点得是数字（秒）"))?;
                let 结束 = 段[1]
                    .parse::<f32>()
                    .map_err(|_| 错(行号, 行, "段的终点得是数字（秒）"))?;
                段们.push(片段 {
                    开始,
                    结束,
                    用: 取引号(& 段[3..].join(" ")).unwrap_or_default(),
                });
            }
            _ => return Err(错(行号, 行, format!(".kiwistar 里不认「{指令}」"))),
        }
    }

    工程.星轨.insert(当前名, (时长, 段们));
    Ok(())
}

// ============================================================
// 生成 Rust
// ============================================================

impl 工程 {
    /// 星轨里的片段，展开成「在时间 + 原条件」的规则。
    fn 星轨规则(&self) -> Vec<规则> {
        let mut out = Vec::new();
        for (星轨名, (_, 段们)) in &self.星轨 {
            for 段 in 段们 {
                let Some(warp) = self.图形.get(&段.用) else {
                    continue;
                };
                for r in warp {
                    out.push(规则 {
                        名: 星轨名.clone(),
                        当: 条件::并且(
                            Box::new(条件::在时间(段.开始, 段.结束)),
                            Box::new(r.当.clone()),
                        ),
                        就: r.就.clone(),
                    });
                }
            }
        }
        out
    }

    /// 全部规则：手写的 + 图形的 + 星轨展开的。
    pub fn 全部规则(&self) -> Vec<规则> {
        let mut v = self.场景.规则们.clone();
        let mut 图形: Vec<&规则> = self.图形.values().flatten().collect();
        图形.sort_by(|a, b| a.名.cmp(&b.名));
        v.extend(图形.into_iter().cloned());
        v.extend(self.星轨规则());
        v
    }

    pub fn 生成(&self) -> String {
        let mut s = String::new();
        let 版本 = env!("CARGO_PKG_VERSION");

        let _ = writeln!(s, "// 这个文件是 Kiwi 生成的（v{版本}）。别改这里，改 .kiwi / .kiwiwarp。");
        let _ = writeln!(s, "// 编译时间：随手生成，不影响逻辑");
        let _ = writeln!(s);
        let _ = writeln!(s, "use kiwi_core::prelude::*;");
        let _ = writeln!(s);
        let _ = writeln!(s, "fn main() {{");

        // 原生 Rust 先跑
        for 块 in &self.场景.原生 {
            let _ = writeln!(s, "    // ---- 原生 Rust ----");
            for l in 块.lines() {
                let _ = writeln!(s, "    {l}");
            }
        }

        let _ = writeln!(
            s,
            "    let 游戏 = Kiwi::new(\"{}\").size({:.1}, {:.1})",
            self.场景.名, self.场景.宽, self.场景.高
        );

        for 东西 in &self.场景.东西们 {
            let _ = write!(
                s,
                "        .thing(Thing::new(\"{}\").at({:.1}, {:.1})",
                东西.名, 东西.x, 东西.y
            );
            if let Some(v) = 东西.会动 {
                let _ = write!(s, ".moves({:.1})", v);
            }
            if let Some(v) = 东西.会掉 {
                let _ = write!(s, ".falls({:.1})", v);
            }
            if let Some((w, h, 色)) = & 东西.方块 {
                let _ = write!(s, ".square({:.1}, {:.1}, {})", w, h, 颜色(色));
            }
            if 东西.是玩家 {
                let _ = write!(s, ".player()");
            }
            if 东西.不会动 {
                let _ = write!(s, ".ground()");
            }
            if 东西.会转 {
                let _ = write!(s, ".spins()");
            }
            if 东西.能吃 {
                let _ = write!(s, ".edible()");
            }
            if let Some(t) = & 东西.文字 {
                let _ = write!(s, ".text(\"{}\")", 转义(t));
            }
            let _ = writeln!(s, ")");
        }

        let 规则们 = self.全部规则();
        if !规则们.is_empty() {
            let _ = writeln!(s, "        .rules(vec![");
            for r in &规则们 {
                let _ = writeln!(
                    s,
                    "            规则表::new(\"{}\", {}, vec![{}]),",
                    r.名,
                    生成条件(&r.当),
                    r.就.iter().map(生成动作).collect::<Vec<_>>().join(", ")
                );
            }
            let _ = writeln!(s, "        ])");
        }

        let _ = writeln!(s, "        ;");
        let _ = writeln!(s, "    游戏.run();");
        let _ = writeln!(s, "}}");
        s
    }
}

fn 转义(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn 颜色(s: &str) -> String {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255) as f32 / 255.0;
        format!("Color::srgb({r:.3}, {g:.3}, {b:.3})")
    } else {
        "Color::WHITE".into()
    }
}

fn 生成条件(c: &条件) -> String {
    match c {
        条件::总是 => "条件::总是".into(),
        条件::按住(k) => format!("条件::按住(键::{})", 键变体(k)),
        条件::松开(k) => format!("条件::松开(键::{})", 键变体(k)),
        条件::按下(k) => format!("条件::按下(键::{})", 键变体(k)),
        条件::站在地上(n) => format!("条件::站在地上(\"{}\")", n),
        条件::碰到(a, b) => format!("条件::碰到(\"{}\", \"{}\")", a, b),
        条件::掉出屏幕(n) => format!("条件::掉出屏幕(\"{}\")", n),
        条件::在时间(a, b) => format!("条件::在时间({a:.2}, {b:.2})"),
        条件::并且(a, b) => format!(
            "条件::并且(Box::new({}), Box::new({}))",
            生成条件(a),
            生成条件(b)
        ),
    }
}

fn 键变体(k: &str) -> String {
    match k {
        "左" => "左".into(),
        "右" => "右".into(),
        "上" => "上".into(),
        "下" => "下".into(),
        "空格" => "空格".into(),
        "回车" => "回车".into(),
        _ => "空格".into(),
    }
}

fn 生成动作(a: &动作) -> String {
    match a {
        动作::设速度(n, v) => format!("动作::设速度(\"{}\", {:.1})", n, v),
        动作::往上跳(n, v) => format!("动作::往上跳(\"{}\", {:.1})", n, v),
        动作::消失(n) => format!("动作::消失(\"{}\")", n),
        动作::加分(n) => format!("动作::加分({})", n),
        动作::说(t) => format!("动作::说(\"{}\")", 转义(t)),
        动作::回到(n, x, y) => format!("动作::回到(\"{}\", {:.1}, {:.1})", n, x, y),
    }
}
