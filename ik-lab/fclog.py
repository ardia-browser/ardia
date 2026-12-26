import re,sys
log=open(sys.argv[1],errors='replace').read()
grabs=len(re.findall(r'-> zwp_input_method_v2[@#]\d+\.grab_keyboard',log)); keys=re.findall(r'-> zwp_virtual_keyboard_v1[@#]\d+\.key\((\d+), (\d+), (\d+)\)',log)
d=[(int(t),int(s)) for t,c,s in keys if c=='111' and t!='0']; pairs=sum(1 for a,b in zip(d,d[1:]) if a[1]==0 and b[1]==1 and a[0]==b[0])
print(f'fcitx5 grabs={grabs} keys sent={len(keys)} Delete events={len(d)} release+press pairs with one time={pairs} first={d[:8]}')
