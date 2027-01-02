use browsing::history::DAY_MS;
use browsing::history_index::{PageText, parse_full_text_query};
use std::time::Instant;
use storage::full_text::{FullTextStore, IndexDocument, IndexPolicy};
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}
fn vocab(n: usize) -> Vec<String> {
    let syl = [
        "ka", "ro", "mi", "ten", "sol", "ver", "an", "der", "in", "str", "ab", "le", "con", "pre",
        "ion", "ing", "al", "qu", "ex", "tor", "um", "ber", "ly", "fa", "gen",
    ];
    let mut r = Rng(0x9E3779B97F4A7C15);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let k = 1 + (r.next() % 4) as usize + usize::from(i > 200);
        let mut w = String::new();
        for _ in 0..k {
            w.push_str(syl[(r.next() % syl.len() as u64) as usize]);
        }
        out.push(w);
    }
    out
}
fn body(r: &mut Rng, v: &[String], words: usize) -> String {
    let mut s = String::with_capacity(words * 7);
    let n = v.len() as f64;
    for i in 0..words {
        let idx = (n.powf(r.unit()) - 1.0) as usize;
        if i > 0 {
            s.push(if i % 17 == 0 { '\u{2019}' } else { ' ' });
        }
        if i % 23 == 0 {
            let w = &v[idx.min(v.len() - 1)];
            let mut c = w.chars();
            s.extend(c.next().unwrap().to_uppercase());
            s.push_str(c.as_str());
        } else {
            s.push_str(&v[idx.min(v.len() - 1)]);
        }
    }
    s
}
fn words_for(r: &mut Rng) -> usize {
    let u = r.unit();
    if u < 0.02 {
        18_000
    } else if u < 0.2 {
        5_000
    } else if u < 0.7 {
        1_500
    } else {
        300
    }
}
fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f64 * p) as usize]
}
fn main() {
    let arg = |n: usize, d: usize| {
        std::env::args()
            .nth(n)
            .and_then(|s| s.parse().ok())
            .unwrap_or(d)
    };
    let (docs, repeat) = (arg(1, 1500), arg(2, 1));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ft.db");
    let mut store = FullTextStore::open(&path, &[7u8; 32]).unwrap();
    let v = vocab(50_000);
    let mut r = Rng(42);
    let now = 20_000 * DAY_MS;
    let policy = IndexPolicy::default();
    let (mut up, mut bytes, mut split, mut seal) = (Vec::new(), 0usize, 0.0, 0.0);
    for i in 0..docs {
        let n = words_for(&mut r);
        let b = body(&mut r, &v, n);
        let text = PageText::plain(&b);
        for k in 0..repeat {
            bytes += b.len();
            let url = format!("https://s{}.example{}.com/p/{i}/{k}", i % 7, i % 40);
            let t = Instant::now();
            store
                .upsert(
                    &IndexDocument {
                        profile: "default",
                        url: &url,
                        source: None,
                        title: "Some page title",
                        text: &text,
                        visited_ms: now - i as i64 * 1000,
                        keep_earlier: false,
                    },
                    &policy,
                    now,
                )
                .unwrap();
            up.push(t.elapsed().as_secs_f64() * 1e6);
        }
        if i < 300 {
            let t = Instant::now();
            browsing::history_index::with_index_keys("", &b, |k| std::hint::black_box(k.len()));
            split += t.elapsed().as_secs_f64() * 1e6;
            let t = Instant::now();
            std::hint::black_box(PageText::plain(&b));
            seal += t.elapsed().as_secs_f64() * 1e6;
        }
    }
    let sum: f64 = up.iter().sum();
    println!(
        "ingest docs={} text={}MB mean={:.0}us p50={:.0} p95={:.0} p99={:.0} throughput={:.1}MB/s  tokenize={:.0}us clamp={:.0}us",
        up.len(),
        bytes >> 20,
        sum / up.len() as f64,
        pct(up.clone(), 0.5),
        pct(up.clone(), 0.95),
        pct(up, 0.99),
        bytes as f64 / sum,
        split / 300.0,
        seal / 300.0
    );
    store.reclaim().unwrap();
    println!(
        "disk={}KB text={}KB",
        std::fs::metadata(&path).unwrap().len() >> 10,
        bytes >> 10
    );
    drop(store);
    let store = FullTextStore::open_reader(&path, &[7u8; 32]).unwrap();
    for (name, q, limit) in [
        ("common", v[3].clone(), 50),
        ("common-omni", v[3].clone(), 3),
        ("mid", v[900].clone(), 50),
        ("rare", v[41_000].clone(), 50),
        ("two", format!("{} {}", v[10], v[300]), 50),
        ("site", format!("site:example3.com {}", v[3]), 50),
        ("prefix", v[500].chars().take(3).collect(), 50),
        ("none", "zzzzqqq".to_owned(), 50),
    ] {
        let parsed = parse_full_text_query(&q);
        let (mut ts, mut hits) = (Vec::new(), 0);
        for _ in 0..15 {
            let t = Instant::now();
            hits = store
                .search("default", &parsed, limit, &policy, now, &|| false)
                .unwrap()
                .len();
            ts.push(t.elapsed().as_secs_f64() * 1e6);
        }
        println!(
            "search {name:12} hits={hits:3} p50={:.0}us p95={:.0}us",
            pct(ts.clone(), 0.5),
            pct(ts, 0.95)
        );
    }
}
