const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {test} = require('node:test');
const vm = require('node:vm');

function fixture() {
  const listeners = {}, queued = [], requests = [];
  let image = null;
  const title = {dataset:{logoLoad:'game'},isConnected:true,querySelector:()=>image};
  const document = {
    querySelector: selector => selector === '.home-title-button' ? title : null,
    addEventListener(type, listener) { (listeners[type] ||= []).push(listener); },
  };
  const source = readFileSync('web/home.js','utf8').replace(/^import .*$/gm,'').replace(/^export /gm,'');
  const home = vm.runInNewContext(`${source}; ({installHomeNavigation,syncHomePresentation})`, {
    document, window:{addEventListener(){}}, matchMedia:()=>({matches:false,addEventListener(){}}), ResizeObserver:class {observe(){} disconnect(){}},
    queueMicrotask: callback => queued.push(callback), syncHomeBackdrop(){},
  });
  home.installHomeNavigation((action,id)=>requests.push({action,id}),()=>true);
  return {title, requests, home,
    flush() { while(queued.length)queued.shift()(); },
    image(value) { image=value; },
    emit(type) { for(const listener of listeners[type]||[])listener({target:{matches:selector=>selector==='.home-title-logo',closest:()=>title}}); },
  };
}

test('an already rendered first home requests its logo after navigation listeners install', () => {
  const app=fixture();
  assert.deepEqual(app.requests,[]);
  app.flush();
  assert.deepEqual(app.requests,[{action:'home-logo-load',id:'game'}]);
});

test('the text title remains until the current image loads and returns after an image error', () => {
  const app=fixture();
  assert.equal(app.title.dataset.logoReady,'false');
  app.image({complete:false,naturalWidth:0,naturalHeight:0});
  app.home.syncHomePresentation();
  assert.equal(app.title.dataset.logoReady,'false');
  app.image({complete:true,naturalWidth:1200,naturalHeight:200});
  app.emit('load');
  assert.equal(app.title.dataset.logoReady,'true');
  app.image({complete:true,naturalWidth:0,naturalHeight:0});
  app.emit('error');
  assert.equal(app.title.dataset.logoReady,'false');
});

test('leaving home before the queued callback does not start a stale image lookup', () => {
  const app=fixture();
  app.title.isConnected=false;
  app.flush();
  assert.deepEqual(app.requests,[]);
});
