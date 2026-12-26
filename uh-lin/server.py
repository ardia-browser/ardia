import base64, hashlib, http.server, json, sys, threading, time, urllib.parse
port, log = int(sys.argv[1]), sys.argv[2]
PAGE = '''<!doctype html><title>%(t)s</title><link rel=icon href="data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'><circle r='9' cx='8' cy='8' fill='teal'/></svg>">
<body style="font:20px sans-serif;height:5000px"><a id=next style="position:fixed;top:0;left:0;right:0;height:260px;background:#cfe8e4;font-size:40px">next, from %(t)s</a><h1 style="margin-top:300px">%(t)s</h1><input id=f>%(x)s<script>
const q=new URLSearchParams(location.search);if(q.get('n'))document.getElementById('next').href=location.pathname+'?n='+(+q.get('n')+1);
const kind=performance.getEntriesByType('navigation')[0].type;
document.addEventListener('visibilitychange',()=>fetch('/report',{method:'POST',keepalive:true,body:JSON.stringify({vis:location.pathname,now:document.visibilityState})}));
const first=kind==='navigate'&&!sessionStorage.getItem(location.href);sessionStorage.setItem(location.href,1);
onpageshow=()=>{if(first){f.value='typed in %(t)s';scrollTo(0,1500)}setTimeout(()=>fetch('/report',{method:'POST',body:JSON.stringify(
{url:location.pathname+location.search,title:document.title,len:history.length,y:Math.round(scrollY),field:f.value,seen:document.visibilityState,nav:performance.getEntriesByType('navigation')[0].type})}),900)};
%(j)s</script>'''
KIND = {
 'audio': "const c=new AudioContext(),o=c.createOscillator();o.connect(c.destination);o.start();c.resume();",
 'call': "(async()=>{const a=new RTCPeerConnection(),b=new RTCPeerConnection();window.k=[a,b];a.onicecandidate=e=>e.candidate&&b.addIceCandidate(e.candidate);b.onicecandidate=e=>e.candidate&&a.addIceCandidate(e.candidate);a.createDataChannel('x');await a.setLocalDescription(await a.createOffer());await b.setRemoteDescription(a.localDescription);await b.setLocalDescription(await b.createAnswer());await a.setRemoteDescription(b.localDescription)})();",
 'download': "setTimeout(()=>{const l=document.createElement('a');l.href='/slow.bin';l.download='slow.bin';document.body.append(l);l.click()},1500);",
 'ws': "window.w=new WebSocket('ws://'+location.host+'/socket');w.onopen=()=>w.send('hi');",
 'idb': "indexedDB.open('d',1).onupgradeneeded=e=>e.target.result.createObjectStore('s');setTimeout(()=>{indexedDB.open('d',1).onsuccess=e=>{const s=e.target.result.transaction('s','readwrite').objectStore('s');const spin=()=>{s.put(1,'k').onsuccess=spin};spin();const f=document.createElement('iframe');f.src='/idb-peer';document.body.append(f)}},400);",
 'idb-peer': "indexedDB.open('d',1).onsuccess=e=>{e.target.result.transaction('s','readwrite').objectStore('s').put(2,'k')};",
 'lock': "navigator.locks.request('held',()=>new Promise(()=>{}));",
 'notes': "document.getElementById('next').style.cssText='position:fixed;top:0;left:0;right:0;height:230px;background:#cfe8e4;font-size:34px;z-index:1';f.style.cssText='position:fixed;top:120px;left:20px;width:420px;font-size:26px;z-index:2';document.body.insertAdjacentHTML('beforeend',Array.from({length:110},(_,i)=>'<div style=\"position:absolute;left:20px;top:'+(330+i*42)+'px;font-size:24px\">Note '+(i+1)+'</div>').join(''));",
 'form': "f.style.display='none';const a=document.createElement('textarea');a.style='position:fixed;top:300px;left:0;right:0;height:300px;font-size:30px';a.oninput=()=>fetch('/report',{method:'POST',body:JSON.stringify({typed:a.value})});document.body.append(a);",
 'data': "if(q.get('set')&&first){document.cookie='kept=1;max-age=99999';localStorage.setItem('kept','1')}fetch('/report',{method:'POST',body:JSON.stringify({cookie:document.cookie.includes('kept'),local:!!localStorage.getItem('kept')})});",
 'static': "f.style.display='none';setTimeout(()=>fetch('/report',{method:'POST',body:JSON.stringify({static:location.pathname,text:a.value,nav:kind})}),900);a.oninput=()=>fetch('/report',{method:'POST',body:JSON.stringify({typed:a.value})});",
 'leave': "onbeforeunload=e=>{e.preventDefault();return 'stay'};",
 'post': "if(!location.search.includes('posted')){const m=document.createElement('form');m.method='post';m.action='/post?posted=1';document.body.append(m);setTimeout(()=>m.submit(),1200)}",
}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(self,*a): pass
    def note(self,**k):
        with open(log,'a') as f: f.write(json.dumps({'t':round(time.time(),2),**k})+'\n')
    def page(self):
        u=urllib.parse.urlparse(self.path); kind=u.path.strip('/').split('/')[0]; t=(u.path.strip('/')+' '+u.query).strip()
        b=(PAGE%{'t':t,'x':'<textarea id=a style="position:fixed;top:300px;left:0;right:0;height:300px;font-size:30px"></textarea>' if kind=='static' else '','j':KIND.get(kind,'')}).encode()
        self.send_response(200); self.send_header('Content-Type','text/html'); self.send_header('Content-Length',str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        if self.path=='/socket':
            k=base64.b64encode(hashlib.sha1((self.headers['Sec-WebSocket-Key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()).decode()
            self.send_response(101); self.send_header('Upgrade','websocket'); self.send_header('Connection','Upgrade'); self.send_header('Sec-WebSocket-Accept',k); self.end_headers(); self.wfile.flush()
            self.note(socket='open')
            while self.rfile.read(1): pass
            self.close_connection=True; self.note(socket='closed'); return
        if self.path.startswith('/worker'):
            self.note(worker=self.path); self.send_response(204); self.send_header('Content-Length','0'); self.end_headers(); return
        if self.path=='/slow.bin':
            self.send_response(200); self.send_header('Content-Type','application/octet-stream'); self.send_header('Content-Length','100000000'); self.end_headers()
            try:
                while True: self.wfile.write(b'x'*4096); self.wfile.flush(); time.sleep(1)
            except OSError: self.note(download='ended'); return
        self.page()
    def do_POST(self):
        body=self.rfile.read(int(self.headers.get('Content-Length',0)))
        if self.path=='/report':
            self.note(**json.loads(body)); self.send_response(204); self.send_header('Content-Length','0'); self.end_headers(); return
        self.page()
http.server.ThreadingHTTPServer(('127.0.0.1',port),H).serve_forever()
