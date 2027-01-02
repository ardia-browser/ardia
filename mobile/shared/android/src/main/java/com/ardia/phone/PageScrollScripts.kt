package com.ardia.phone

import java.util.UUID

internal object PageScrollScripts {
    private const val KEY_PLACEHOLDER = "ARDIA_CAPTURE_KEY"
    private const val SCROLL_PLACEHOLDER = "ARDIA_SCROLL_Y"

    private const val PUT = """var put=function(e,a,c){if(a===null)e.removeAttribute('style');else e.setAttribute('style',a);if(e.style.cssText!==c)e.style.cssText=c;};"""

    private const val BACK = """var back=function(l){var own=function(x,p,v,i){if(v)x[0].style.setProperty(p,v,i);else x[0].style.removeProperty(p);};l.forEach(function(x){own(x,'opacity',x[3],x[4]);});l.forEach(function(x){getComputedStyle(x[0]).opacity;});l.forEach(function(x){own(x,'transition-property',x[5],x[6]);if(x[0].style.cssText!==x[2])return;if(x[1]===null)x[0].removeAttribute('style');else x[0].setAttribute('style',x[1]);});};"""

    fun newKey(): String = "ardia-scroll-capture-${UUID.randomUUID()}"

    fun script(source: String, key: String, cssY: String? = null): String =
        source.replace(KEY_PLACEHOLDER, key).replace(SCROLL_PLACEHOLDER, cssY ?: "null")

    const val ZOOMED = """(function(){return window.visualViewport&&window.visualViewport.scale>1.01?1:0;})()"""

    const val MARK = """(function(k){var t=Symbol.for(k);if(Object.prototype.hasOwnProperty.call(window,t))return 0;if(window.visualViewport&&window.visualViewport.scale>1.01)return 2;Object.defineProperty(window,t,{value:{list:[]},configurable:true,enumerable:false,writable:false});return 1;})('ARDIA_CAPTURE_KEY')"""

    const val HIDE_FIXED = """(function(k){${BACK}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var w=window[t],n=0,stuck=function(e){var p=getComputedStyle(e).position;return p==='fixed'||p==='sticky';},free=w.list.filter(function(x){return !stuck(x[0]);});back(free);w.list=w.list.filter(function(x){return free.indexOf(x)<0;});var roots=[document.documentElement];while(roots.length){var all=roots.pop().querySelectorAll('*');for(var i=0;i<all.length;i++){var e=all[i],s=e.style;if(e.shadowRoot)roots.push(e.shadowRoot);if(!stuck(e))continue;var known=w.list.some(function(x){return x[0]===e;});if(known&&s.getPropertyValue('opacity')==='0'&&s.getPropertyPriority('opacity')==='important')continue;if(!known)w.list.push([e,e.getAttribute('style'),s.cssText,s.getPropertyValue('opacity'),s.getPropertyPriority('opacity'),s.getPropertyValue('transition-property'),s.getPropertyPriority('transition-property')]);s.setProperty('transition-property','none','important');s.setProperty('opacity','0','important');n++;}}return free.length+n;})('ARDIA_CAPTURE_KEY')"""

    const val SCROLL = """(function(k,y){${PUT}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);return Math.round(se.scrollTop);})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val SHOW_FIXED = """(function(k,y){${PUT}${BACK}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var n=window[t].list.length;back(window[t].list);window[t].list=[];if(y!==null){var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);}return n;})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val OWNS = """(function(k){return Object.prototype.hasOwnProperty.call(window,Symbol.for(k))?1:0;})('ARDIA_CAPTURE_KEY')"""

    const val DROP = """(function(k){var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return 0;delete window[t];return 1;})('ARDIA_CAPTURE_KEY')"""
}
