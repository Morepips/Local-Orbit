//! Std-only logic behind Orbit's harness tools: memory, regex/glob/grep,
//! planner, background processes, clipboard and read-only git. No crates, so
//! it can be unit tested anywhere. `harness_tools.rs` adapts it to tool calls.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- memory

/// One saved note. Stored one per line: id \t unix_secs \t tags \t text,
/// with tab/newline/backslash escaped, so the file stays human readable.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u64,
    pub saved: u64,
    pub tags: String,
    pub text: String,
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "")
}
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' { out.push(c); continue; }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(o) => { out.push('\\'); out.push(o); }
            None => out.push('\\'),
        }
    }
    out
}

pub const MEMORY_MAX_NOTES: usize = 400;
pub const MEMORY_MAX_NOTE_CHARS: usize = 1200;

pub struct Memory { pub path: PathBuf }

impl Memory {
    pub fn load(&self) -> Vec<Note> {
        let Ok(raw) = fs::read_to_string(&self.path) else { return Vec::new() };
        raw.lines().filter_map(|line| {
            let mut p = line.splitn(4, '\t');
            Some(Note { id: p.next()?.parse().ok()?, saved: p.next()?.parse().ok()?, tags: unesc(p.next()?), text: unesc(p.next()?) })
        }).collect()
    }
    fn store(&self, notes: &[Note]) -> Result<(), String> {
        if let Some(dir) = self.path.parent() { fs::create_dir_all(dir).map_err(|e| format!("Could not create the memory folder: {e}"))?; }
        let body: String = notes.iter().map(|n| format!("{}\t{}\t{}\t{}\n", n.id, n.saved, esc(&n.tags), esc(&n.text))).collect();
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, body).map_err(|e| format!("Could not save memory: {e}"))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("Could not save memory: {e}"))
    }
    /// Adds a note. Saving the same text again only refreshes it. When the
    /// store is full the oldest notes are dropped (compaction).
    pub fn remember(&self, text: &str, tags: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() { return Err("Nothing to remember: text is empty.".into()); }
        let text: String = text.chars().take(MEMORY_MAX_NOTE_CHARS).collect();
        let mut notes = self.load();
        let now = now_secs();
        if let Some(n) = notes.iter_mut().find(|n| n.text.eq_ignore_ascii_case(&text)) {
            n.saved = now;
            if !tags.trim().is_empty() { n.tags = tags.trim().to_string(); }
            let id = n.id;
            self.store(&notes)?;
            return Ok(format!("Already remembered as #{id}; refreshed it."));
        }
        let id = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        notes.push(Note { id, saved: now, tags: tags.trim().to_string(), text });
        let mut dropped = 0;
        while notes.len() > MEMORY_MAX_NOTES {
            let oldest = notes.iter().enumerate().min_by_key(|(_, n)| n.saved).map(|(i, _)| i).unwrap_or(0);
            notes.remove(oldest);
            dropped += 1;
        }
        self.store(&notes)?;
        Ok(if dropped > 0 { format!("Remembered as #{id}. Dropped {dropped} oldest note(s) to stay under {MEMORY_MAX_NOTES}.") } else { format!("Remembered as #{id}.") })
    }
    /// Ranks notes by how many query words they contain (text and tags), newest first on ties.
    pub fn recall(&self, query: &str, limit: usize) -> String {
        let notes = self.load();
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut scored: Vec<(usize, &Note)> = notes.iter().map(|n| {
            let hay = format!("{} {}", n.text, n.tags).to_lowercase();
            (words.iter().filter(|w| hay.contains(w.as_str())).count(), n)
        }).filter(|(s, _)| words.is_empty() || *s > 0).collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.saved.cmp(&a.1.saved)));
        if scored.is_empty() { return "No matching memories.".into(); }
        scored.iter().take(limit.clamp(1, 30)).map(|(_, n)| {
            if n.tags.is_empty() { format!("#{}: {}", n.id, n.text) } else { format!("#{} [{}]: {}", n.id, n.tags, n.text) }
        }).collect::<Vec<_>>().join("\n")
    }
    pub fn forget(&self, id: u64) -> Result<String, String> {
        let mut notes = self.load();
        let before = notes.len();
        notes.retain(|n| n.id != id);
        if notes.len() == before { return Err(format!("No memory #{id}.")); }
        self.store(&notes)?;
        Ok(format!("Forgot #{id}."))
    }
}

pub fn now_secs() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

// ---------------------------------------------------------------- regex
// Small pattern matcher: literals . [set] [^set] \d \w \s \b-less,
// * + ? (greedy), ^ $, and top-level | alternation. No groups.

#[derive(Debug, Clone)]
enum Atom { Any, Lit(char), Set(Vec<(char, char)>, bool) }
#[derive(Debug, Clone)]
struct Piece { atom: Atom, min: usize, max: usize }
#[derive(Debug, Clone)]
struct Branch {
    start: bool,
    end: bool,
    pieces: Vec<Piece>,
    literal: Option<String>,
    prefix: String,
    suffix: String,
}
pub struct Regex { branches: Vec<Branch>, fold: bool }

fn class_for(c: char) -> Option<(Vec<(char, char)>, bool)> {
    match c {
        'd' => Some((vec![('0', '9')], false)),
        'D' => Some((vec![('0', '9')], true)),
        'w' => Some((vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')], false)),
        'W' => Some((vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')], true)),
        's' => Some((vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')], false)),
        'S' => Some((vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')], true)),
        _ => None,
    }
}

impl Regex {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Regex, String> {
        if pattern.is_empty() { return Err("The pattern is empty.".into()); }
        let chars: Vec<char> = pattern.chars().collect();
        let mut branches = Vec::new();
        let mut cur = Branch { start: false, end: false, pieces: Vec::new(), literal: None, prefix: String::new(), suffix: String::new() };
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            i += 1;
            let atom = match c {
                '|' => { branches.push(cur); cur = Branch { start: false, end: false, pieces: Vec::new(), literal: None, prefix: String::new(), suffix: String::new() }; continue; }
                '^' if cur.pieces.is_empty() => { cur.start = true; continue; }
                '$' if i == chars.len() || chars[i] == '|' => { cur.end = true; continue; }
                '.' => Atom::Any,
                '\\' => {
                    let n = *chars.get(i).ok_or("The pattern ends with a lone backslash.")?;
                    i += 1;
                    match class_for(n) { Some((r, neg)) => Atom::Set(r, neg), None => Atom::Lit(match n { 'n' => '\n', 't' => '\t', o => o }) }
                }
                '[' => {
                    let mut neg = false;
                    if chars.get(i) == Some(&'^') { neg = true; i += 1; }
                    let mut ranges = Vec::new();
                    let mut closed = false;
                    while i < chars.len() {
                        let mut a = chars[i];
                        i += 1;
                        if a == ']' && !ranges.is_empty() { closed = true; break; }
                        if a == '\\' && i < chars.len() {
                            let n = chars[i]; i += 1;
                            if let Some((r, false)) = class_for(n) { ranges.extend(r); continue; }
                            a = match n { 'n' => '\n', 't' => '\t', o => o };
                        }
                        if chars.get(i) == Some(&'-') && i + 1 < chars.len() && chars[i + 1] != ']' {
                            ranges.push((a, chars[i + 1])); i += 2;
                        } else { ranges.push((a, a)); }
                    }
                    if !closed { return Err("Unclosed [ in the pattern.".into()); }
                    Atom::Set(ranges, neg)
                }
                '*' | '+' | '?' => return Err(format!("Nothing before '{c}' to repeat.")),
                '(' | ')' | '{' => return Err("Groups and {n,m} repeats are not supported; use | at the top level and * + ?.".into()),
                o => Atom::Lit(o),
            };
            let (min, max) = match chars.get(i) {
                Some('*') => { i += 1; (0, usize::MAX) }
                Some('+') => { i += 1; (1, usize::MAX) }
                Some('?') => { i += 1; (0, 1) }
                _ => (1, 1),
            };
            cur.pieces.push(Piece { atom, min, max });
        }
        branches.push(cur);
        if !ignore_case {
            for branch in &mut branches {
                let literal = |piece: &Piece| match piece {
                    Piece { atom: Atom::Lit(character), min: 1, max: 1 } => Some(*character),
                    _ => None,
                };
                branch.literal = branch.pieces.iter().map(literal).collect();
                if branch.literal.is_none() {
                    if branch.start {
                        branch.prefix = branch.pieces.iter().map_while(literal).collect();
                    }
                    if branch.end {
                        let suffix: Vec<_> = branch.pieces.iter().rev().map_while(literal).collect();
                        branch.suffix = suffix.into_iter().rev().collect();
                    }
                }
            }
        }
        Ok(Regex { branches, fold: ignore_case })
    }
    fn atom_matches(&self, atom: &Atom, c: char) -> bool {
        let eq = |a: char, b: char| if self.fold { a.to_lowercase().eq(b.to_lowercase()) } else { a == b };
        match atom {
            Atom::Any => true,
            Atom::Lit(l) => eq(*l, c),
            Atom::Set(ranges, neg) => {
                let hit = ranges.iter().any(|(a, b)| (*a <= c && c <= *b)
                    || (self.fold && { let lc = c.to_lowercase().next().unwrap_or(c); let uc = c.to_uppercase().next().unwrap_or(c); (*a <= lc && lc <= *b) || (*a <= uc && uc <= *b) }));
                hit != *neg
            }
        }
    }
    fn try_match(
        &self,
        pieces: &[Piece],
        text: &[char],
        end: bool,
        budget: &mut usize,
    ) -> Option<bool> {
        *budget = budget.checked_sub(1)?;
        let Some((piece, rest)) = pieces.split_first() else {
            return Some(!end || text.is_empty());
        };
        let mut matched = 0;
        for character in text.iter().take(piece.max) {
            *budget = budget.checked_sub(1)?;
            if !self.atom_matches(&piece.atom, *character) {
                break;
            }
            matched += 1;
        }
        for count in (piece.min..=matched).rev() {
            if self.try_match(rest, &text[count..], end, budget)? {
                return Some(true);
            }
        }
        Some(false)
    }

    fn matches_branch(&self, branch: &Branch, text: &[char]) -> bool {
        if branch.pieces.iter().all(|piece| piece.min == 1 && piece.max == 1) {
            let width = branch.pieces.len();
            let Some(last) = text.len().checked_sub(width) else { return false };
            let first = if branch.end { last } else { 0 };
            let last = if branch.start { 0 } else { last };
            return (first..=last).any(|offset| branch.pieces.iter()
                .zip(&text[offset..offset + width])
                .all(|(piece, character)| self.atom_matches(&piece.atom, *character)));
        }

        // Most lines settle quickly. Cap both the recursion depth and work
        // before switching to the iterative matcher for ambiguous patterns.
        if branch.pieces.len() <= 64 {
            let mut budget = text.len().saturating_mul(2).saturating_add(64);
            let starts = if branch.start { 0 } else { text.len() };
            for offset in 0..=starts {
                match self.try_match(&branch.pieces, &text[offset..], branch.end, &mut budget) {
                    Some(true) => return true,
                    Some(false) if offset == starts => return false,
                    Some(false) => {}
                    None => break,
                }
            }
        }

        // Work backwards from the end of the pattern. Each position is visited
        // once per piece, even when several repetitions can match the same text.
        let mut next = vec![!branch.end; text.len() + 1];
        next[text.len()] = true;
        let mut current = vec![false; next.len()];
        for piece in branch.pieces.iter().rev() {
            let optional = piece.min == 0;
            let repeats = piece.max > 1;
            current[text.len()] = optional && next[text.len()];
            for (index, character) in text.iter().enumerate().rev() {
                current[index] = (optional && next[index])
                    || (self.atom_matches(&piece.atom, *character)
                        && (next[index + 1] || (repeats && current[index + 1])));
            }
            std::mem::swap(&mut next, &mut current);
        }
        if branch.start { next[0] } else { next.into_iter().any(|value| value) }
    }

    pub fn is_match(&self, line: &str) -> bool {
        let characters = std::cell::OnceCell::new();
        self.branches.iter().any(|branch| {
            if let Some(literal) = &branch.literal {
                return match (branch.start, branch.end) {
                    (true, true) => line == literal,
                    (true, false) => line.starts_with(literal),
                    (false, true) => line.ends_with(literal),
                    (false, false) => line.contains(literal),
                };
            }
            if !line.starts_with(&branch.prefix) || !line.ends_with(&branch.suffix) {
                return false;
            }
            let text: &Vec<char> = characters.get_or_init(|| line.chars().collect());
            self.matches_branch(branch, text)
        })
    }
}

// ---------------------------------------------------------------- glob

/// Matches `*` (not across /), `**` (across folders) and `?` against a relative path using / separators.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    // One row of the wildcard match table. Multiple wildcards never recurse.
    let path: Vec<char> = path.replace('\\', "/").chars().collect();
    let mut matched = vec![false; path.len() + 1];
    matched[0] = true;
    let normalized = pattern.replace('\\', "/");
    let mut pattern = normalized.chars().peekable();
    while let Some(token) = pattern.next() {
        if token == '*' {
            let recursive = pattern.next_if_eq(&'*').is_some();
            if recursive { pattern.next_if_eq(&'/'); }
            for i in 1..matched.len() {
                matched[i] = matched[i] || (matched[i-1] && (recursive || path[i-1] != '/'));
            }
        } else {
            for i in (1..matched.len()).rev() {
                matched[i] = matched[i-1] && if token == '?' { path[i-1] != '/' } else { path[i-1] == token };
            }
            matched[0] = false;
        }
    }
    matched[path.len()]
}

// Visit paths in stable order, stopping as soon as enough actual matches are found.
fn visit_files(
    root: &Path, check: &dyn Fn() -> Result<(), String>,
    mut visit: impl FnMut(&Path) -> bool,
) -> Result<bool, String> {
    let mut stack = vec![(root.to_path_buf(), true)];
    let mut remaining = 50_000usize;
    let start = std::time::Instant::now();
    let mut partial = false;
    while let Some((path, directory)) = stack.pop() {
        check()?;
        if start.elapsed().as_secs() >= 8 { return Ok(true); }
        if !directory {
            if visit(&path) { break; }
            continue;
        }
        let Ok(entries) = fs::read_dir(&path) else { partial = true; continue };
        let base = stack.len();
        for entry in entries {
            if remaining == 0 { partial = true; break; }
            remaining -= 1;
            if remaining % 128 == 0 { check()?; }
            let Ok(entry) = entry else { partial = true; continue };
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() || !(kind.is_dir() || kind.is_file()) { continue; }
            if crate::tools::skip_discovery(&entry.file_name().to_string_lossy(), kind.is_dir()) { continue; }
            stack.push((entry.path(), kind.is_dir()));
        }
        stack[base..].sort_unstable_by(|a,b| b.0.cmp(&a.0));
    }
    Ok(partial)
}

fn rel(root: &Path, p: &Path) -> String { p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/") }

pub fn glob_files(root: &Path, pattern: &str, limit: usize, check: &dyn Fn() -> Result<(), String>) -> Result<String, String> {
    if pattern.len() > 1024 { return Err("Use a shorter file pattern.".into()); }
    let mut hits = Vec::new();
    let partial = visit_files(root, check, |p| {
        let r = rel(root, p);
        if glob_match(pattern, &r) { hits.push(r); }
        hits.len() >= limit
    })?;
    if hits.len() >= limit { hits.push(format!("(stopped at {limit} matches)")); }
    else if partial { hits.push("(partial search; narrow the folder)".into()); }
    Ok(if hits.is_empty() { "No files match.".into() } else { hits.join("\n") })
}

pub fn grep_files(root: &Path, pattern: &str, file_glob: Option<&str>, ignore_case: bool, limit: usize,
                  check: &dyn Fn() -> Result<(), String>) -> Result<String, String> {
    let re = Regex::new(pattern, ignore_case)?;
    if file_glob.is_some_and(|g| g.len() > 1024) { return Err("Use a shorter file pattern.".into()); }
    let nested = file_glob.map(|g| format!("**/{g}"));
    let mut out = Vec::new();
    let partial = visit_files(root, check, |p| {
        let r = rel(root, p);
        if let Some((g, deep)) = file_glob.zip(nested.as_deref()) {
            if !glob_match(g, &r) && !glob_match(deep, &r) { return false; }
        }
        if !fs::metadata(p).is_ok_and(|m| m.len() <= 1024 * 1024) { return false; }
        let Ok(text) = fs::read_to_string(p) else { return false };
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                out.push(format!("{}:{}: {}", r, i + 1, line.trim().chars().take(200).collect::<String>()));
                if out.len() >= limit { return true; }
            }
        }
        false
    })?;
    if out.len() >= limit { out.push(format!("(stopped at {limit} matches)")); }
    else if partial { out.push("(partial search; narrow the folder)".into()); }
    Ok(if out.is_empty() { "No matches.".into() } else { out.join("\n") })
}

// ---------------------------------------------------------------- planner

#[derive(Clone, Debug, PartialEq)]
pub struct Step { pub text: String, pub state: char } // ' ' todo, '~' doing, 'x' done

pub struct Planner { steps: Mutex<Vec<Step>> }
impl Planner {
    pub const fn new() -> Planner { Planner { steps: Mutex::new(Vec::new()) } }
    pub fn set(&self, items: &[String]) -> Result<String, String> {
        if items.is_empty() || items.len() > 30 { return Err("A plan needs 1 to 30 steps.".into()); }
        *self.steps.lock().map_err(|_| "plan lock poisoned")? = items.iter().map(|t| Step { text: t.trim().to_string(), state: ' ' }).collect();
        Ok(self.show())
    }
    pub fn mark(&self, number: usize, state: &str) -> Result<String, String> {
        let ch = match state { "todo" => ' ', "doing" => '~', "done" => 'x', _ => return Err("state must be todo, doing or done.".into()) };
        { let mut s = self.steps.lock().map_err(|_| "plan lock poisoned")?;
          let step = number.checked_sub(1).and_then(|i| s.get_mut(i)).ok_or_else(|| format!("No step {number}."))?;
          step.state = ch; }
        Ok(self.show())
    }
    pub fn show(&self) -> String {
        let s = self.steps.lock().map(|g| g.clone()).unwrap_or_default();
        if s.is_empty() { return "No plan yet.".into(); }
        let done = s.iter().filter(|x| x.state == 'x').count();
        let mut out = format!("Plan ({done}/{} done):\n", s.len());
        for (i, x) in s.iter().enumerate() { out.push_str(&format!("{}. [{}] {}\n", i + 1, x.state, x.text)); }
        out.trim_end().to_string()
    }
}

// ---------------------------------------------------------------- background processes

pub struct Job { child: Child, out_path: PathBuf, label: String }
pub struct Jobs { jobs: Mutex<HashMap<u32, Job>>, next: Mutex<u32>, dir: PathBuf }

impl Jobs {
    pub fn new(dir: PathBuf) -> Jobs { Jobs { jobs: Mutex::new(HashMap::new()), next: Mutex::new(1), dir } }
    /// Starts `program args` in `cwd`, output going to a log file. Returns a job id.
    pub fn start(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<String, String> {
        if self.jobs.lock().map_err(|_| "jobs lock poisoned")?.len() >= 8 { return Err("At most 8 background jobs; stop one first.".into()); }
        fs::create_dir_all(&self.dir).map_err(|e| format!("Could not create the jobs folder: {e}"))?;
        let id = { let mut n = self.next.lock().map_err(|_| "jobs lock poisoned")?; let v = *n; *n += 1; v };
        let out_path = self.dir.join(format!("job-{id}.log"));
        let log = fs::File::create(&out_path).map_err(|e| format!("Could not create the job log: {e}"))?;
        let err_log = log.try_clone().map_err(|e| format!("Could not create the job log: {e}"))?;
        let mut cmd = crate::bundled_command(program);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(err_log));
        if let Some(c) = cwd { cmd.current_dir(c); }
        #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
        let child = cmd.spawn().map_err(|e| format!("Could not start '{program}': {e}"))?;
        let label = format!("{program} {}", args.join(" "));
        self.jobs.lock().map_err(|_| "jobs lock poisoned")?.insert(id, Job { child, out_path, label });
        Ok(format!("Started job {id}."))
    }
    pub fn status(&self, id: u32, tail_bytes: usize) -> Result<String, String> {
        let mut jobs = self.jobs.lock().map_err(|_| "jobs lock poisoned")?;
        let job = jobs.get_mut(&id).ok_or_else(|| format!("No job {id}."))?;
        let state = match job.child.try_wait().map_err(|e| format!("Could not check the job: {e}"))? {
            None => "running".to_string(),
            Some(s) => format!("exited ({})", s.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into())),
        };
        let mut text = String::new();
        if let Ok(mut f) = fs::File::open(&job.out_path) {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            let skip = len.saturating_sub(tail_bytes as u64);
            let mut buf = Vec::new();
            let _ = std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(skip));
            let _ = f.read_to_end(&mut buf);
            text = String::from_utf8_lossy(&buf).into_owned();
        }
        Ok(format!("Job {id} ({}): {state}\n{}", job.label.trim(), text.trim_end()))
    }
    pub fn list(&self) -> String {
        let mut jobs = match self.jobs.lock() { Ok(j) => j, Err(_) => return "jobs lock poisoned".into() };
        if jobs.is_empty() { return "No background jobs.".into(); }
        let mut ids: Vec<u32> = jobs.keys().copied().collect();
        ids.sort();
        ids.iter().map(|id| { let j = jobs.get_mut(id).unwrap(); let st = if matches!(j.child.try_wait(), Ok(None)) { "running" } else { "finished" }; format!("{id}: {st}: {}", j.label.trim()) }).collect::<Vec<_>>().join("\n")
    }
    pub fn stop(&self, id: u32) -> Result<String, String> {
        let mut jobs = self.jobs.lock().map_err(|_| "jobs lock poisoned")?;
        let mut job = jobs.remove(&id).ok_or_else(|| format!("No job {id}."))?;
        let _ = job.child.kill();
        let _ = job.child.wait();
        Ok(format!("Stopped job {id}."))
    }
    pub fn stop_all(&self) { if let Ok(mut j) = self.jobs.lock() { for (_, mut job) in j.drain() { let _ = job.child.kill(); let _ = job.child.wait(); } } }
}

// ---------------------------------------------------------------- clipboard and git (via system tools)

fn run_capture(mut cmd: Command, stdin_text: Option<&str>) -> Result<String, String> {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(if stdin_text.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(|e| format!("Could not start the command: {e}"))?;
    if let (Some(t), Some(mut si)) = (stdin_text, child.stdin.take()) { use std::io::Write; let _ = si.write_all(t.as_bytes()); }
    let out = child.wait_with_output().map_err(|e| format!("The command failed: {e}"))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(text.trim().to_string()) }
}

pub fn clipboard_read() -> Result<String, String> {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"]);
    run_capture(c, None).map(|s| s.chars().take(12_000).collect())
}
pub fn clipboard_write(text: &str) -> Result<String, String> {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-Command", "[Console]::InputEncoding=[Text.Encoding]::UTF8; $t=[Console]::In.ReadToEnd(); Set-Clipboard -Value $t"]);
    run_capture(c, Some(text))?;
    Ok(format!("Copied {} characters to the clipboard.", text.chars().count()))
}

/// Read-only git subcommands only; flags that could write or run code are refused.
pub fn git_args_allowed(args: &[String]) -> Result<(), String> {
    const OK: [&str; 8] = ["status", "diff", "log", "show", "branch", "blame", "rev-parse", "ls-files"];
    let sub = args.first().ok_or("Give a git subcommand.")?;
    if !OK.contains(&sub.as_str()) { return Err(format!("git {sub} is not allowed. Read-only: {}.", OK.join(", "))); }
    for a in &args[1..] {
        let l = a.to_lowercase();
        if l.starts_with("--output") || l == "-c" || l.starts_with("--exec") || l.starts_with("--ext-diff") || l.starts_with("--upload-pack") || l.starts_with("--textconv") { return Err(format!("git option {a} is not allowed.")); }
    }
    if sub == "branch" && args[1..].iter().any(|a| !matches!(a.as_str(),
        "-a" | "-r" | "-v" | "-vv" | "--list" | "--all" | "--remotes" | "--show-current")) {
        return Err("git branch is limited to listing (-a, -r, -v, --show-current).".into());
    }
    Ok(())
}
pub fn git_available() -> bool {
    let mut c = crate::bundled_command("git"); c.arg("--version"); run_capture(c, None).is_ok()
}
pub fn git_run(repo: &Path, args: &[String]) -> Result<String, String> {
    git_args_allowed(args)?;
    let mut c = crate::bundled_command("git");
    c.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_EXTERNAL_DIFF").arg("-C").arg(repo)
        .args(["--no-pager", "-c", "core.fsmonitor=false", "-c", "color.ui=false"])
        .arg(&args[0]);
    if matches!(args[0].as_str(), "diff" | "show" | "log") {
        c.args(["--no-ext-diff", "--no-textconv"]);
    }
    c.args(&args[1..]);
    run_capture(c, None).map(|s| { let t: String = s.chars().take(12_000).collect(); if t.is_empty() { "(no output)".into() } else { t } })
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("orbit-harness-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test] fn memory_roundtrip_dedupe_forget() {
        let d = tmp("mem"); let m = Memory { path: d.join("m.tsv") };
        assert!(m.remember("User likes dark mode\nand tabs\there", "prefs").unwrap().contains("#1"));
        assert!(m.remember("The repo is at C:\\dev\\local-orbit", "").unwrap().contains("#2"));
        assert!(m.remember("the repo is at c:\\dev\\local-orbit", "path").unwrap().contains("Already"));
        assert_eq!(m.load().len(), 2);
        assert!(m.recall("dark mode", 5).starts_with("#1 [prefs]: User likes dark mode\nand tabs\there"));
        assert!(m.recall("repo", 5).contains("[path]"));
        assert_eq!(m.recall("zzz", 5), "No matching memories.");
        m.forget(1).unwrap();
        assert!(m.forget(1).is_err());
        assert_eq!(m.load().len(), 1);
        assert!(m.remember("   ", "").is_err());
    }
    #[test] fn memory_compacts_oldest() {
        let d = tmp("cmp"); let m = Memory { path: d.join("m.tsv") };
        let mut notes = Vec::new();
        for i in 1..=MEMORY_MAX_NOTES as u64 { notes.push(Note { id: i, saved: 1000 + i, tags: String::new(), text: format!("note {i}") }); }
        m.store(&notes).unwrap();
        let msg = m.remember("brand new", "").unwrap();
        assert!(msg.contains("Dropped 1"), "{msg}");
        let after = m.load();
        assert_eq!(after.len(), MEMORY_MAX_NOTES);
        assert!(!after.iter().any(|n| n.text == "note 1"));
        assert!(after.iter().any(|n| n.text == "brand new"));
    }
    #[test] fn regex_cases() {
        let t = |p: &str, s: &str| Regex::new(p, false).unwrap().is_match(s);
        assert!(t("fn \\w+\\(", "pub fn main() {"));
        assert!(!t("^fn", "pub fn main"));
        assert!(t("^pub", "pub fn"));
        assert!(t("main\\(\\)$", "fn main()"));
        assert!(!t("main\\(\\)$", "fn main() {"));
        assert!(t("a.*z", "a1234z"));
        assert!(t("colou?r", "color") && t("colou?r", "colour"));
        assert!(t("[0-9]+\\.[0-9]+", "v0.1.20"));
        assert!(!t("^[^a-z]+$", "abc"));
        assert!(t("cat|dog", "hotdog") && !t("cat|dog", "bird"));
        assert!(t("TODO|FIXME", "// FIXME later"));
        assert!(Regex::new("hello", true).unwrap().is_match("HeLLo"));
        assert!(Regex::new("[a-c]x", true).unwrap().is_match("Bx"));
        assert!(!t("a+b", "b") && t("a+b", "aaab"));
        assert!(t("x*y", "y"));
        assert!(t("^.*blue.+copper$", "amber blue and copper"));
        assert!(!t("^.*blue.+copper$", "amber blue and copper!"));
        assert!(t("^a?b*$", "") && !t("^a+b*$", ""));
        assert!(t("^é.$", "éñ"));
        assert!(Regex::new("(a)", false).is_err());
        assert!(Regex::new("*a", false).is_err());
        assert!(Regex::new("[abc", false).is_err());
        assert!(Regex::new("", false).is_err());
        assert!(t("\\d\\d:\\d\\d", "at 12:30"));
    }
    #[test] fn glob_cases() {
        assert!(!glob_match(&("*a".repeat(100) + "b"), &"a".repeat(200)));
        assert!(glob_match("**/*.rs", "src/é.rs"));
        assert!(glob_match("*.rs", "main.rs") && !glob_match("*.rs", "src/main.rs"));
        assert!(glob_match("**/*.rs", "src/main.rs") && glob_match("**/*.rs", "main.rs"));
        assert!(glob_match("src/**", "src/a/b.txt"));
        assert!(glob_match("src/?.rs", "src/a.rs") && !glob_match("src/?.rs", "src/ab.rs"));
        assert!(glob_match("src\\*.rs", "src/x.rs"));
    }
    #[test] fn grep_and_glob_on_disk() {
        let d = tmp("grep");
        fs::create_dir_all(d.join("src/deep")).unwrap();
        fs::create_dir_all(d.join("node_modules/x")).unwrap();
        fs::write(d.join("src/a.rs"), "fn alpha() {}\n// TODO fix\n").unwrap();
        fs::write(d.join("src/deep/b.rs"), "fn beta() {}\n").unwrap();
        fs::write(d.join("src/c.txt"), "TODO in text\n").unwrap();
        fs::write(d.join("node_modules/x/skip.rs"), "fn alpha() {}\n").unwrap();
        fs::write(d.join("bin.dat"), [0xff, 0xfe, 0x00]).unwrap();
        let all = glob_files(&d, "**/*.rs", 50, &|| Ok(())).unwrap();
        assert_eq!(all, "src/a.rs\nsrc/deep/b.rs");
        let g = grep_files(&d, "fn \\w+\\(\\)", Some("*.rs"), false, 50, &|| Ok(())).unwrap();
        assert_eq!(g, "src/a.rs:1: fn alpha() {}\nsrc/deep/b.rs:1: fn beta() {}");
        let t = grep_files(&d, "todo", None, true, 50, &|| Ok(())).unwrap();
        assert!(t.contains("src/a.rs:2") && t.contains("src/c.txt:1"));
        assert_eq!(grep_files(&d, "nothing-here", None, false, 5, &|| Ok(())).unwrap(), "No matches.");
        let lim = grep_files(&d, "TODO", None, false, 1, &|| Ok(())).unwrap();
        assert!(lim.contains("stopped at 1"));
        assert!(grep_files(&d, "(", None, false, 5, &|| Ok(())).is_err());
    }
    #[test]
    fn search_stops_on_results_and_respects_privacy_and_cancellation() {
        let d = tmp("discovery");
        fs::create_dir_all(d.join(".SSH")).unwrap();
        for f in [".env", ".env.production", "signing.pem", ".SSH/config", ".npmrc"] {
            fs::write(d.join(f), "private_marker").unwrap();
        }
        for i in 0..45 { fs::write(d.join(format!("a{i}.txt")), "other").unwrap(); }
        fs::write(d.join("z.rs"), "needle").unwrap();
        let ok = || Ok(());
        assert_eq!(grep_files(&d, "private_marker", None, false, 10, &ok).unwrap(), "No matches.");
        assert!(grep_files(&d, "needle", None, false, 1, &ok).unwrap().contains("z.rs:1"));
        assert!(glob_files(&d, "*.rs", 1, &ok).unwrap().contains("z.rs"));
        assert!(glob_files(&d, "*", 1, &|| Err("Stopped".into())).is_err());
        let visits = std::cell::Cell::new(0);
        visit_files(&d, &ok, |_| { visits.set(visits.get()+1); true }).unwrap();
        assert_eq!(visits.get(), 1);
    }
    #[test] fn planner_flow() {
        let p = Planner::new();
        assert_eq!(p.show(), "No plan yet.");
        assert!(p.set(&[]).is_err());
        p.set(&["a".into(), "b".into()]).unwrap();
        let s = p.mark(1, "done").unwrap();
        assert!(s.starts_with("Plan (1/2 done)") && s.contains("1. [x] a") && s.contains("2. [ ] b"));
        assert!(p.mark(3, "done").is_err() && p.mark(0, "done").is_err() && p.mark(1, "bogus").is_err());
        assert!(p.mark(2, "doing").unwrap().contains("2. [~] b"));
    }
    #[cfg(unix)]
    #[test] fn background_jobs() {
        let d = tmp("jobs"); let j = Jobs::new(d.clone());
        j.start("sh", &["-c".into(), "echo hello; sleep 30".into()], None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let st = j.status(1, 1000).unwrap();
        assert!(st.contains("running") && st.contains("hello"), "{st}");
        assert!(j.list().contains("1: running"));
        j.start("sh", &["-c".into(), "echo done; exit 3".into()], None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(j.status(2, 1000).unwrap().contains("exited (3)"));
        assert!(j.stop(1).unwrap().contains("Stopped"));
        assert!(j.stop(1).is_err() && j.status(1, 10).is_err());
        assert!(j.start("definitely-not-a-program", &[], None).is_err());
        j.stop_all();
        assert_eq!(j.list(), "No background jobs.");
    }
    #[test] fn git_guard() {
        let a = |v: &[&str]| git_args_allowed(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(a(&["status", "-sb"]).is_ok() && a(&["log", "--oneline", "-5"]).is_ok() && a(&["branch", "-a"]).is_ok());
        assert!(a(&["push"]).is_err() && a(&["commit", "-m", "x"]).is_err() && a(&["reset", "--hard"]).is_err());
        assert!(a(&["branch", "--unset-upstream"]).is_err());
        assert!(a(&["branch", "newbranch"]).is_err() && a(&["branch", "-D", "x"]).is_err());
        assert!(a(&["diff", "--output=x"]).is_err() && a(&["log", "-c", "core.pager=sh"]).is_err());
        assert!(a(&[]).is_err());
    }
    #[test] fn git_reads_a_real_repo() {
        let d = tmp("git");
        let sh = |args: &[&str]| Command::new("git").arg("-C").arg(&d).args(args).output().unwrap();
        sh(&["init", "-q"]); fs::write(d.join("f.txt"), "x").unwrap();
        let out = git_run(&d, &["status".into(), "-s".into()]).unwrap();
        assert!(out.contains("f.txt"), "{out}");
        assert!(git_run(&d, &["push".into()]).is_err());
    }
}
