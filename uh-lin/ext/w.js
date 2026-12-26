let port=null;
const note=async(what,url)=>{const o=new URL(url).origin;let {id}=await chrome.storage.local.get('id');if(!id){id=new URL(url).pathname;await chrome.storage.local.set({id,origin:o})}
 fetch(`${o}/worker?${what}&p=${encodeURIComponent(id)}`).catch(()=>{})};
chrome.tabs.onUpdated.addListener((id,c,t)=>{if(c.status!=='complete'||!t.url?.startsWith('http://127.0.0.1'))return;
 note('up',t.url);
 if(t.url.includes('/native')&&!port){port=chrome.runtime.connectNative('dev.ardia.unloadprobe');port.onMessage.addListener(()=>note('port',t.url));port.onDisconnect.addListener(()=>{note('noport-'+(chrome.runtime.lastError?.message||''),t.url);port=null});port.postMessage({a:1})}});

chrome.alarms.create('tick',{periodInMinutes:0.5});
chrome.alarms.onAlarm.addListener(async()=>{const {id,origin}=await chrome.storage.local.get(['id','origin']);if(origin)note('tick',origin+id)});
