import http.server,json,urllib.parse as u
L={}
N={}
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        p=u.urlparse(self.path);ct='text/html';N[p.path]=N.get(p.path,0)+1
        if p.path=='/r':
            q={k:v[0] for k,v in u.parse_qs(p.query).items()};L[q['k']]=q;body=b'ok'
        elif p.path=='/loads':body=json.dumps(N).encode();ct='application/json'
        elif p.path=='/reset':L.clear();body=b'ok'
        elif p.path=='/state':body=json.dumps(L).encode();ct='application/json'
        elif p.path.endswith('/linkpage'):body=b"<!doctype html><title>links</title><a href='mid' style='position:fixed;inset:0;background:#246;color:#fff;font:40px sans-serif'>link</a>"
        elif '/jump' in p.path:body=b'''<!doctype html><title>jump</title><style>html,body{margin:0;height:100%}#f{height:100%}</style><div id=f></div><script>
const L=[],t0=performance.now(),now=()=>Math.round(performance.now()-t0),z=()=>innerWidth+'x'+innerHeight+'@'+devicePixelRatio+' box'+f.getBoundingClientRect().width+'x'+f.getBoundingClientRect().height;let last='',frames=0,on=0;
const put=(k)=>{const s=z();if(k!='frame'||s!=last){L.push([now()-on,k,s]);last=s}};put('load');addEventListener('resize',()=>put('resize'));
document.addEventListener('visibilitychange',()=>{on=now();put(document.visibilityState)});window.arm=()=>{L.length=0;frames=0;on=now();last='';put('armed')};
const loop=()=>{frames++;put('frame');requestAnimationFrame(loop)};requestAnimationFrame(loop);window.dump=()=>JSON.stringify({frames,L})</script>'''
        elif p.path.startswith('/reopen'):body=b'''<!doctype html><title>Background tab</title><style>body{margin:0;background:#12324a;color:#fff;font:500 26px/1.4 sans-serif;height:100vh;box-sizing:border-box;border:10px solid #ffc400;padding:24px 50px}b{font-size:38px;display:block}</style><p>Size in the background, just before opening<b id=a>-</b><p>Size after opening<b id=z>-</b><p>Reflows when opened<b id=r>-</b><script>const g=()=>innerWidth+' x '+innerHeight;let k=0,l='';window.mark=()=>{l=g();k=0;a.textContent=l;return l};const d=()=>{if(l&&g()!=l){l=g();k++}if(l&&!document.hidden){z.textContent=g();r.textContent=k}};addEventListener('resize',d);const f=()=>{d();requestAnimationFrame(f)};f()</script>'''
        elif p.path.startswith('/demo'):body=b'''<!doctype html><title>Background tab</title><style>body{margin:0;background:#12324a;color:#fff;font:500 30px/1.5 sans-serif;height:100vh;box-sizing:border-box;border:10px solid #ffc400;padding:40px 60px}b{font-size:44px;display:block}</style><p>Laid out in the background at<b id=a></b><p>Size after opening<b id=z></b><p>Reflows when opened<b id=r></b><script>const g=()=>innerWidth+' x '+innerHeight;let f=null,o=false,k=0,l=g();setTimeout(()=>{f=g();a.textContent=f;l=f;k=0},2500);const d=()=>{if(f&&g()!=l){l=g();k++}z.textContent=o?g():'not opened yet';r.textContent=o?k:'-'};document.addEventListener('visibilitychange',()=>{if(!document.hidden)setTimeout(()=>{o=true;d()},400)});addEventListener('resize',d);setInterval(d,200)</script>'''
        else:body=b"""<!doctype html><title>size</title><body style='margin:0;font:600 44px sans-serif;background:#123;color:#fff'><p id=t style='padding:40px'></p><div style='position:fixed;right:0;bottom:0;width:80px;height:80px;background:#fc0'></div><script>
let n=0;const d=()=>{const s=innerWidth+'x'+innerHeight;document.title=t.textContent=s+' '+document.visibilityState+' r'+n;(window.S=window.S||[]).push(s+'@'+devicePixelRatio);fetch('/r?k='+encodeURIComponent(location.pathname)+'&s='+s+'&v='+document.visibilityState+'&n='+n+'&dpr='+devicePixelRatio)};d();addEventListener('resize',()=>{n++;d()});document.addEventListener('visibilitychange',d);let l=innerWidth+'x'+innerHeight;window.T=[];window.F=[];for(const e of ['freeze','resume'])document.addEventListener(e,()=>F.push(e+'@'+Math.round(performance.now()/1000)));setInterval(()=>{T.push(Math.round(performance.now()/100)/10);const s=innerWidth+'x'+innerHeight;if(s!=l){l=s;d()}},300)</script>"""
        if p.path.endswith('/long'):body=body.replace(b"<div style='",b"<div style='height:9000px'></div><div style='",1)
        self.send_response(200);self.send_header('content-type',ct);self.send_header('content-length',str(len(body)));self.end_headers();self.wfile.write(body)
    def log_message(self,*a):pass
http.server.ThreadingHTTPServer(('127.0.0.1',18693),H).serve_forever()
