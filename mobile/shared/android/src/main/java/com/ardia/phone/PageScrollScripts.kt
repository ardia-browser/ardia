package com.ardia.phone

import java.util.UUID

internal object PageScrollScripts {
    private const val KEY_PLACEHOLDER = "ARDIA_CAPTURE_KEY"
    private const val SCROLL_PLACEHOLDER = "ARDIA_SCROLL_Y"

    private const val PUT = """var put=function(e,a,c){if(a===null){e.getAttribute('style');e.removeAttribute('style');}else e.setAttribute('style',a);if(e.style.cssText!==c)e.style.cssText=c;};"""

    private const val BACK = """var ours=function(s,p,v){return s.getPropertyValue(p)===v&&s.getPropertyPriority(p)==='important';},read=function(s,p){return [s.getPropertyValue(p),s.getPropertyPriority(p)];},own=function(s,p,o){if(o[0])s.setProperty(p,o[0],o[1]);else s.removeProperty(p);},back=function(l){var same=l.map(function(x){return x.after===x.e.style.cssText;});l.forEach(function(x){if(ours(x.e.style,'clip-path','inset(50%)'))own(x.e.style,'clip-path',x.clip);});l.forEach(function(x){getComputedStyle(x.e).clipPath;});l.forEach(function(x,i){var s=x.e.style;if(same[i]){put(x.e,x.attribute,x.css);return;}if(ours(s,'transition-property','none'))own(s,'transition-property',x.transition);if(x.attribute===null&&!s.cssText)put(x.e,null,'');});};"""

    fun newKey(): String = "ardia-scroll-capture-${UUID.randomUUID()}"

    fun script(source: String, key: String, cssY: String? = null): String =
        source.replace(KEY_PLACEHOLDER, key).replace(SCROLL_PLACEHOLDER, cssY ?: "null")

    const val ZOOMED = """(function(){return window.visualViewport&&window.visualViewport.scale>1.01?1:0;})()"""

    const val MARK = """(function(k){var t=Symbol.for(k);if(Object.prototype.hasOwnProperty.call(window,t))return 0;if(window.visualViewport&&window.visualViewport.scale>1.01)return 2;Object.defineProperty(window,t,{value:{list:new Map()},configurable:true,enumerable:false,writable:false});return 1;})('ARDIA_CAPTURE_KEY')"""

    const val HIDE_FIXED = """(function(k){${PUT}${BACK}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var list=window[t].list,n=0,stuck=function(e){var p=getComputedStyle(e).position;return p==='fixed'||p==='sticky';},free=Array.from(list.values()).filter(function(x){return !stuck(x.e);});back(free);free.forEach(function(x){list.delete(x.e);});var roots=[document.documentElement];while(roots.length){var all=roots.pop().querySelectorAll('*');for(var i=0;i<all.length;i++){var e=all[i],s=e.style;if(e.shadowRoot)roots.push(e.shadowRoot);if(!stuck(e))continue;var x=list.get(e),again=!!x;if(again&&ours(s,'clip-path','inset(50%)'))continue;if(!again){x={e:e,attribute:e.getAttribute('style'),css:s.cssText};list.set(e,x);}x.clip=read(s,'clip-path');if(!again||!ours(s,'transition-property','none'))x.transition=read(s,'transition-property');s.setProperty('transition-property','none','important');s.setProperty('clip-path','inset(50%)','important');x.after=again?null:s.cssText;n++;}}return free.length+n;})('ARDIA_CAPTURE_KEY')"""

    const val SCROLL = """(function(k,y){${PUT}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);return Math.round(se.scrollTop);})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val SHOW_FIXED = """(function(k,y){${PUT}${BACK}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var list=window[t].list,n=list.size;back(Array.from(list.values()));list.clear();if(y!==null){var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);}return n;})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val OWNS = """(function(k){return Object.prototype.hasOwnProperty.call(window,Symbol.for(k))?1:0;})('ARDIA_CAPTURE_KEY')"""

    const val DROP = """(function(k){var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return 0;delete window[t];return 1;})('ARDIA_CAPTURE_KEY')"""
}
