/// Pull-to-refresh JS injected at document creation.
/// Reads window.__ptrEnabled, which is updated live without reloading.
pub fn flag_script(enabled: bool) -> String {
    format!(
        "window.__ptrEnabled={};",
        if enabled { "true" } else { "false" }
    )
}

pub const HANDLER_SCRIPT: &str = r#"
(function(){
  if (window.__ptrInit) return; window.__ptrInit = true;
  var startY = 0, pulling = false, ind = null, THRESH = 80;
  function scroller(){ return document.scrollingElement || document.documentElement || document.body; }
  function atTop(){ var s = scroller(); return !s || s.scrollTop <= 0; }
  function ensureInd(){
    if (ind) return ind;
    ind = document.createElement('div');
    ind.textContent = '↻';
    ind.setAttribute('style','position:fixed;top:10px;left:50%;z-index:2147483647;width:32px;height:32px;'
      + 'margin-left:-16px;display:flex;align-items:center;justify-content:center;border-radius:50%;background:rgba(0,0,0,0.55);'
      + 'color:#fff;font:20px sans-serif;opacity:0;transition:opacity .12s;pointer-events:none;');
    return ind;
  }
  function show(p){
    var i = ensureInd(); if (!i.isConnected && document.body) document.body.appendChild(i);
    p = Math.max(0, Math.min(1, p));
    i.style.opacity = p;
    i.style.transform = 'scale(' + (0.6 + 0.4*p) + ') rotate(' + (p*270) + 'deg)';
  }
  function hide(){ if (ind) ind.style.opacity = 0; }
  function begin(y){ if (window.__ptrEnabled === true && atTop()){ startY = y; pulling = true; } }
  function move(y){ if (!pulling) return; var d = y - startY; if (d <= 0){ hide(); return; } show(d/THRESH); }
  function end(y){ if (!pulling) return; var d = y - startY; pulling = false; hide();
    if (d >= THRESH && atTop()) location.reload(); }
  addEventListener('touchstart', function(e){ begin(e.touches[0].clientY); }, {passive:true});
  addEventListener('touchmove',  function(e){ move(e.touches[0].clientY); }, {passive:true});
  addEventListener('touchend',   function(e){ var t=e.changedTouches[0]; end(t?t.clientY:startY); }, {passive:true});
  addEventListener('pointerdown', function(e){ if (e.pointerType==='mouse' && e.button!==0) return; begin(e.clientY); });
  addEventListener('pointermove', function(e){ if (pulling) move(e.clientY); });
  addEventListener('pointerup',   function(e){ end(e.clientY); });
  addEventListener('pointercancel', function(){ pulling=false; hide(); });
})();
"#;
