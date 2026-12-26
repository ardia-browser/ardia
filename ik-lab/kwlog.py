import re,sys
def keys(path,pat):
    try: return [tuple(map(int,m)) for m in re.findall(pat,open(path,errors='replace').read())]
    except OSError: return []
a=[(t,c,s) for _,t,c,s in keys(sys.argv[1],r'(?<!-> )wl_keyboard[@#]\d+\.key\((\d+), (\d+), (\d+), (\d+)\)')]
d=[(t,s) for t,c,s in a if c==111]; same=sum(1 for x,y in zip(d,d[1:]) if x[1]==0 and y[1]==1 and x[0]==y[0])
print(f'Ardia received keys={len(a)} different times={len({t for t,_,_ in a})} Delete events={len(d)} release+press with one time={same} first={d[:10]}')
g=open(sys.argv[2],errors='replace').read() if len(sys.argv)>2 else ''; print('fcitx5 grabs',len(re.findall(r'-> zwp_input_method_context_v1[@#]\d+\.grab_keyboard',g)),'keys forwarded',len(re.findall(r'-> zwp_input_method_context_v1[@#]\d+\.key\(',g)))
