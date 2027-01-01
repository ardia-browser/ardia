package com.ardia.phone

import java.util.UUID

internal object PageScrollScripts {
    private const val KEY_PLACEHOLDER = "ARDIA_CAPTURE_KEY"
    private const val SCROLL_PLACEHOLDER = "ARDIA_SCROLL_Y"

    private const val PUT = """var put=function(e,a,c){if(a===null)e.removeAttribute('style');else e.setAttribute('style',a);if(e.style.cssText!==c)e.style.cssText=c;};"""

    fun newKey(): String = "ardia-scroll-capture-${UUID.randomUUID()}"

    fun script(source: String, key: String, cssY: String? = null): String =
        source.replace(KEY_PLACEHOLDER, key).replace(SCROLL_PLACEHOLDER, cssY ?: "null")

    const val ZOOMED = """(function(){return window.visualViewport&&window.visualViewport.scale>1.01?1:0;})()"""

    const val MARK = """(function(k){var t=Symbol.for(k);if(Object.prototype.hasOwnProperty.call(window,t))return 0;if(window.visualViewport&&window.visualViewport.scale>1.01)return 2;Object.defineProperty(window,t,{value:{list:[]},configurable:true,enumerable:false,writable:false});return 1;})('ARDIA_CAPTURE_KEY')"""

    const val HIDE_FIXED = """(function(k){var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var list=window[t].list;var roots=[document.documentElement];while(roots.length){var all=roots.pop().querySelectorAll('*');for(var i=0;i<all.length;i++){var e=all[i];if(e.shadowRoot)roots.push(e.shadowRoot);var p=getComputedStyle(e).position;if(p!=='fixed'&&p!=='sticky')continue;list.push([e,e.getAttribute('style'),e.style.cssText]);e.style.setProperty('transition','none','important');e.style.setProperty('opacity','0','important');}}return list.length;})('ARDIA_CAPTURE_KEY')"""

    const val SCROLL = """(function(k,y){${PUT}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);return Math.round(se.scrollTop);})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val SHOW_FIXED = """(function(k,y){${PUT}var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return -1;var list=window[t].list,n=list.length,all=function(){for(var i=n-1;i>=0;i--)put(list[i][0],list[i][1],list[i][2]);};all();for(var i=0;i<n;i++)list[i][0].style.setProperty('transition','none','important');for(var i=0;i<n;i++)getComputedStyle(list[i][0]).opacity;all();list.length=0;if(y!==null){var se=document.scrollingElement||document.documentElement,r=document.documentElement,els=r===se?[r]:[r,se],kept=[];for(var j=0;j<els.length;j++){kept.push([els[j].getAttribute('style'),els[j].style.cssText]);els[j].style.setProperty('scroll-behavior','auto','important');}se.scrollTop=y;for(var j=0;j<els.length;j++)put(els[j],kept[j][0],kept[j][1]);}return n;})('ARDIA_CAPTURE_KEY',ARDIA_SCROLL_Y)"""

    const val OWNS = """(function(k){return Object.prototype.hasOwnProperty.call(window,Symbol.for(k))?1:0;})('ARDIA_CAPTURE_KEY')"""

    const val DROP = """(function(k){var t=Symbol.for(k);if(!Object.prototype.hasOwnProperty.call(window,t))return 0;delete window[t];return 1;})('ARDIA_CAPTURE_KEY')"""
}
