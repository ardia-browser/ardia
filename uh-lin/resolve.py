import re, sys
p = sys.argv[1]; s = open(p).read()
parts = re.findall(r'<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n', s, re.S)
assert len(parts) == 3, len(parts)
ours, theirs = parts[0]
keep = theirs[:theirs.index('    fn defer_abandoned_profile')]
picks = iter([keep + ours, parts[1][0], parts[2][0]])
s = re.sub(r'<<<<<<< [^\n]*\n.*?=======\n.*?>>>>>>> [^\n]*\n', lambda m: next(picks), s, flags=re.S)
assert 'defer_abandoned_profile' not in s and 'fn can_release_unused_profile' in s and 'fn sweep_later' in s
open(p, 'w').write(s)
