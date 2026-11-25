# The brands grep of T6.6: every mark in core/src/brands.rs, and its near-misses
# (edit distance 1 or 2, by word n-gram), against every string of a definitions
# file. Run from the repository root: python3 -I <this file> <definitions.json>.
# The "embedded" lines are substrings of whole-word marks and are expected noise.
import json, re, sys
src = open('core/src/brands.rs').read()
marks = []
for name in ['BLOCKED', 'BLOCKED_EMBEDDED', 'BLOCKED_HEADER']:
    m = re.search(r'pub const %s: &\[&str\] = &\[(.*?)\];' % name, src, re.S)
    body = re.sub(r'//[^\n]*', '', m.group(1))
    marks += re.findall(r'"([^"]+)"', body)
marks = sorted(set(marks))
v = json.load(open(sys.argv[1]))
texts = []
def walk(x):
    if isinstance(x, str): texts.append(x)
    elif isinstance(x, list): [walk(y) for y in x]
    elif isinstance(x, dict): [walk(y) for y in x.values()]
walk(v['families'])
words = []
for t in texts:
    words += re.findall(r'[a-z0-9]+', t.lower())
vocab = sorted(set(words))
def ed(a, b):
    prev = list(range(len(b)+1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j]+1, cur[j-1]+1, prev[j-1]+(ca != cb)))
        prev = cur
    return prev[-1]
# n-grams of the vocabulary sequence (per text) for multi-word marks
grams = {}
for t in texts:
    w = re.findall(r'[a-z0-9]+', t.lower())
    for n in (1, 2, 3):
        for i in range(len(w)-n+1):
            grams.setdefault(n, set()).add(' '.join(w[i:i+n]))
print("marks:", len(marks), "candidate words:", len(vocab))
for mk in marks:
    n = len(mk.split())
    for g in sorted(grams.get(n, ())):
        d = ed(mk, g)
        if d <= 2:
            print(f"{mk!r:24} {g!r:28} distance {d}")
    # embedded: substring anywhere (no spaces)
    if n == 1:
        for wd in vocab:
            if mk in wd and wd != mk:
                print(f"{mk!r:24} {wd!r:28} embedded")
