// Keep the native select as the form value, focus target and accessible fallback.
(() => {
  let owner, menu, active;
  const enabled = o => o && !o.matches(':disabled') && !o.hidden;
  function close(){
    if(!owner)return;
    owner.removeAttribute('aria-expanded');
    owner.removeAttribute('aria-controls');
    owner.removeAttribute('aria-activedescendant');
    menu.remove();
    owner=menu=null;
  }
  function highlight(i){
    if(!enabled(owner.options[i]))return;
    active=i;
    const item=menu.children[i];
    menu.querySelector('.active')?.classList.remove('active');
    item.classList.add('active');
    owner.setAttribute('aria-activedescendant',item.id);
    item.scrollIntoView({block:'nearest'});
  }
  function choose(i){
    const field=owner;
    if(!field||field.matches(':disabled')||!enabled(field.options[i]))return;
    close();
    if(field.selectedIndex===i)return;
    field.selectedIndex=i;
    for(const type of ['input','change'])field.dispatchEvent(new Event(type,{bubbles:true}));
  }
  function open(field){
    close();
    field.focus({preventScroll:true});
    owner=field;
    menu=document.createElement('div');
    menu.id='bridge-options';
    menu.setAttribute('role','listbox');
    menu.setAttribute('aria-label',field.labels?.[0]?.firstChild?.textContent||field.id||field.name);
    field.setAttribute('aria-expanded','true');
    field.setAttribute('aria-controls',menu.id);
    for(const o of field.options){
      const row=document.createElement('div');
      const index=o.index;
      row.id=`bridge-option-${index}`;
      row.setAttribute('role','option');
      row.setAttribute('aria-selected',String(o.selected));
      row.setAttribute('aria-disabled',String(!enabled(o)));
      row.hidden=o.hidden;
      row.textContent=o.label;
      row.onclick=()=>choose(index);
      menu.append(row);
    }
    menu.onmousedown=e=>e.preventDefault();
    (field.closest('dialog')||document.body).append(menu);
    const r=field.getBoundingClientRect();
    menu.anchorTop=r.top;
    const above=r.top-14, below=innerHeight-r.bottom-14;
    const up=below<Math.min(menu.scrollHeight+2,310)&&above>below;
    menu.style.maxHeight=`${Math.max(0,Math.min(310,up?above:below))}px`;
    menu.style.minWidth=`${Math.min(r.width,innerWidth-20)}px`;
    menu.style.left=`${Math.max(10,Math.min(r.left,innerWidth-menu.offsetWidth-10))}px`;
    menu.style.top=`${up?r.top-menu.offsetHeight-5:r.bottom+5}px`;
    active=-1;
    highlight(enabled(field.selectedOptions[0])?field.selectedIndex:[...field.options].findIndex(enabled));
  }
  const eligible=field=>field instanceof HTMLSelectElement&&!field.multiple&&field.size<=1&&!field.matches(':disabled');
  document.addEventListener('mousedown',e=>{
    if(e.button!==0)return;
    if(eligible(e.target)){
      e.preventDefault();
      if(owner===e.target)close();else open(e.target);
    }else if(!menu?.contains(e.target))close();
  },true);
  document.addEventListener('keydown',e=>{
    const field=e.target;
    if(!eligible(field))return;
    if(!owner){
      if(['Enter',' ','ArrowUp','ArrowDown','F4'].includes(e.key)){e.preventDefault();open(field)}
      return;
    }
    if(e.key==='Tab'){close();return}
    if(!['Escape','Enter',' ','ArrowDown','ArrowUp','Home','End'].includes(e.key)){
      if(e.key.length===1)close();
      return;
    }
    e.preventDefault();e.stopPropagation();
    if(e.key==='Escape')return close();
    if(['Enter',' '].includes(e.key))return choose(active);
    const indices=[...owner.options].filter(enabled).map(o=>o.index);
    const pos=indices.indexOf(active);
    highlight(indices[e.key==='Home'?0:e.key==='End'?indices.length-1:Math.max(0,Math.min(indices.length-1,pos+(e.key==='ArrowUp'?-1:1)))]);
  },true);
  document.addEventListener('focusout',e=>{if(e.target===owner)close()});
  document.addEventListener('scroll',e=>{
    if(menu && e.target!==menu && owner.getBoundingClientRect().top!==menu.anchorTop)close();
  },true);
  window.addEventListener('resize',close);
  window.addEventListener('blur',close);
  new MutationObserver(records=>{
    if(owner&&(!owner.isConnected||owner.matches(':disabled')||records.some(r=>owner.contains(r.target))))close();
  }).observe(document.body,{childList:true,subtree:true,attributes:true,attributeFilter:['disabled']});
  document.documentElement.classList.add('custom-select');
})();
