/* Reading a comic: pages in the size of this screen, turned by remote control, touch, mouse or
   keys. */
(function () {
  'use strict';
  var app = window.app;
  var get = app.get;
  var stage = get('stage');
  var sheet = get('sheet');

  var comic = null;
  var page = 0;
  var onScreen = 1;
  var rtl = false;
  // 'page' fits a page, 'two' puts two side by side, 'wide' is large and scrolls, and 'panels'
  // goes from panel to panel.
  var mode = app.recall('mode', app.isTv ? 'panels' : 'page');
  // In 'panels': the panel on screen, and the panels of pages once they are found.
  var panel = 0;
  var panels = {};
  var warned = false;
  // The reader chose how pages are shown since this comic was opened.
  var chosen = false;
  // Where a large page is scrolled to, as a part of it, while the screen changes.
  var stay = null;
  // When the reader last did something here.
  var active = Date.now();
  // Loaded pictures by their address, and the shape of pages: width by height.
  var pictures = {};
  var shapes = {};
  // Goes up with each page wanted, so that a late picture does not replace a newer page.
  var turn = 0;
  var format = null;

  function landscape() { return window.innerWidth > window.innerHeight; }
  // A page as wide as a TV would show very little of itself at a time.
  function share(n) { return landscape() && !(shapes[n] > 1) ? 0.72 : 1; }

  // ---- Pictures ----

  function findFormat(done) {
    if (format) return done();
    var probe = new Image();
    probe.onload = probe.onerror = function () {
      format = probe.width === 1 ? 'webp' : 'jpeg';
      done();
    };
    probe.src = 'data:image/webp;base64,UklGRiQAAABXRUJQVlA4IBgAAAAwAQCdASoBAAEAAwA0JaQAA3AA/vuUAAA=';
  }

  function addressOf(n, part) {
    var dots = Math.min(window.devicePixelRatio || 1, 2);
    var width = Math.round(window.innerWidth * dots * (mode === 'wide' ? share(n) : 1));
    var height = mode === 'wide' ? 0 : Math.round(window.innerHeight * dots);
    return '/comic/' + comic.id + '/' + n + '?w=' + width + '&h=' + height +
      '&look=' + app.look + '&as=' + format + '&v=' + comic.version +
      (part ? '&part=' + part.map(function (v) { return v.toFixed(4); }).join(',') : '');
  }

  /* Calls `done` with the picture of a page or of a part of it, or with nothing if there is
     none. */
  function load(n, done, part) {
    var address = addressOf(n, part);
    var kept = pictures[address];
    if (!kept) {
      kept = pictures[address] = { page: n, image: new Image(), state: '', waiting: [] };
      var finish = function (state) {
        kept.state = state;
        if (state === 'failed') delete pictures[address];
        var waiting = kept.waiting;
        kept.waiting = [];
        waiting.forEach(function (call) { call(state === 'there' ? kept.image : null); });
      };
      kept.image.onload = function () {
        if (!part) shapes[n] = kept.image.naturalWidth / kept.image.naturalHeight;
        finish('there');
      };
      kept.image.onerror = function () { finish('failed'); };
      kept.image.alt = '';
      kept.image.src = address;
    }
    var call = function (image) {
      // Two pages in one get the whole width, which is known only now.
      if (!part && image && comic && addressOf(n) !== address && mode === 'wide' && shapes[n] > 1) {
        return load(n, done);
      }
      done(image);
    };
    if (kept.state === 'there') call(kept.image); else kept.waiting.push(call);
  }
  function loadAll(pages, done) {
    var images = [];
    var missing = pages.length;
    pages.forEach(function (n, i) {
      load(n, function (image) {
        images[i] = image;
        missing -= 1;
        if (!missing) done(images);
      });
    });
  }
  /* TVs and e-readers have little memory. */
  function forget() {
    Object.keys(pictures).forEach(function (address) {
      var n = pictures[address].page;
      if (n < page - 2 || n > page + onScreen + 2) delete pictures[address];
    });
  }

  // ---- Pages ----

  function isPair(n) {
    return mode === 'two' && landscape() && n > 0 && n + 1 < comic.pages &&
      shapes[n] < 1 && shapes[n + 1] < 1;
  }

  function show(n, atEnd, keep) {
    if (mode === 'panels') return showPanel(n, atEnd ? Infinity : 0, keep);
    turn += 1;
    var mine = turn;
    var wanted = [n];
    if (mode === 'two' && landscape() && n > 0 && n + 1 < comic.pages) wanted.push(n + 1);
    var slow = setTimeout(function () { note('Loading…'); }, 400);
    loadAll(wanted, function (images) {
      clearTimeout(slow);
      if (mine !== turn || !comic) return;
      if (!images[0]) return failed(n, function () { show(n, atEnd, keep); });
      note('');
      // Slices of a strip would be too narrow to read.
      if (mode === 'page' && !chosen && shapes[n] < 0.5 && shapes[n] * window.innerHeight < window.innerWidth * 0.6) {
        mode = 'wide';
        return show(n, atEnd, keep);
      }
      var moved = page !== n;
      page = n;
      onScreen = images[1] && isPair(n) ? 2 : 1;
      layOut(images.slice(0, onScreen), atEnd);
      tellOfMenu();
      if (moved && !keep) savePlace(700);
      drawMenu();
      forget();
      [n + onScreen, n + onScreen + 1, n - 1].forEach(function (next) {
        if (next >= 0 && next < comic.pages) load(next, function () {});
      });
    });
  }

  // ---- Panel by panel ----

  /* Calls `done` with the places of the panels on a page, or with nothing. */
  function findPanels(n, done) {
    if (panels[n]) return done(panels[n]);
    var from = comic.id;
    var way = rtl;
    app.ask('GET', '/comic/' + from + '/' + n + '/stops?rtl=' + (rtl ? 'yes' : 'no'), null, function (status, text) {
      if (!comic || comic.id !== from || way !== rtl) return;
      if (status !== 200) return done(null);
      var found = JSON.parse(text);
      panels[n] = found.stops;
      if (found.problem && !warned) {
        warned = true;
        hint('Panels are found the simple way. ' + found.problem);
      }
      done(found.stops);
    });
  }

  function showPanel(n, at, keep) {
    turn += 1;
    var mine = turn;
    var slow = setTimeout(function () { note('Loading…'); }, 400);
    var again = function () { clearTimeout(slow); failed(n, function () { showPanel(n, at, keep); }); };
    findPanels(n, function (stops) {
      if (mine !== turn || !comic) return clearTimeout(slow);
      if (!stops) return again();
      at = Math.min(at, stops.length - 1);
      load(n, function (image) {
        clearTimeout(slow);
        if (mine !== turn || !comic) return;
        if (!image) return again();
        note('');
        var moved = page !== n;
        page = n;
        panel = at;
        onScreen = 1;
        layOut([image]);
        tellOfMenu();
        if (moved && !keep) savePlace(700);
        drawMenu();
        getReady(n, at, stops);
      }, stops[at]);
    });
  }
  /* The next panel and the one before are there when they are wanted, and nothing else is. */
  function getReady(n, at, stops) {
    var near = [addressOf(n, stops[at])];
    var want = function (of, part) {
      near.push(addressOf(of, part));
      load(of, function () {}, part);
    };
    if (at + 1 < stops.length) want(n, stops[at + 1]);
    if (at > 0) want(n, stops[at - 1]);
    var next = panels[n + 1];
    if (next) want(n + 1, next[0]);
    Object.keys(pictures).forEach(function (address) {
      if (near.indexOf(address) < 0) delete pictures[address];
    });
    if (!next && n + 1 < comic.pages) {
      var mine = turn;
      findPanels(n + 1, function (found) {
        if (found && mine === turn && mode === 'panels') load(n + 1, function () {}, found[0]);
      });
    }
  }

  function layOut(images, atEnd) {
    var wide = mode === 'wide';
    var room = window.innerHeight;
    var across = 0;
    images.forEach(function (image) { across += image.naturalWidth / image.naturalHeight; });
    var height = Math.min(room, window.innerWidth / across);
    stage.className = wide ? 'scrolls' : '';
    sheet.textContent = '';
    if (rtl) images.reverse();
    images.forEach(function (image) {
      var shape = image.naturalWidth / image.naturalHeight;
      var width = wide ? stage.clientWidth * share(page) : height * shape;
      image.style.width = Math.round(width) + 'px';
      image.style.height = Math.round(width / shape) + 'px';
      sheet.appendChild(image);
    });
    scrolling += 1;
    stage.scrollTop = atEnd ? stage.scrollHeight : stay !== null ? stay * stage.scrollHeight : 0;
    stay = null;
  }

  var scrolling = 0;
  function scrollBy(by) {
    scrolling += 1;
    var mine = scrolling;
    var from = stage.scrollTop;
    var to = Math.max(0, Math.min(from + by, stage.scrollHeight - stage.clientHeight));
    if (app.look === 'paper' || !window.requestAnimationFrame) { stage.scrollTop = to; return; }
    var since = Date.now();
    var step = function () {
      if (mine !== scrolling) return;
      var part = Math.min(1, (Date.now() - since) / 220);
      stage.scrollTop = from + (to - from) * part * (2 - part);
      if (part < 1) requestAnimationFrame(step);
    };
    step();
  }

  function forward() {
    if (!comic) return;
    if (mode === 'panels' && panels[page] && panel + 1 < panels[page].length) {
      return showPanel(page, panel + 1);
    }
    var rest = stage.scrollHeight - stage.clientHeight - stage.scrollTop;
    if (mode === 'wide' && rest > 8) return scrollBy(stage.clientHeight * 0.8);
    nextPage();
  }
  function backward() {
    if (!comic) return;
    if (mode === 'panels' && panel > 0) return showPanel(page, panel - 1);
    if (mode === 'wide' && stage.scrollTop > 8) return scrollBy(-stage.clientHeight * 0.8);
    previousPage(true);
  }
  function nextPage() {
    if (page + onScreen >= comic.pages) return theEnd();
    show(page + onScreen);
  }
  function previousPage(atEnd) {
    if (page === 0) return;
    if (mode !== 'two' || !landscape() || page < 3) return show(page - 1, atEnd);
    // Whether the two before lie side by side is known once they are loaded.
    turn += 1;
    var mine = turn;
    loadAll([page - 2, page - 1], function () {
      if (mine === turn && comic) show(isPair(page - 2) ? page - 2 : page - 1);
    });
  }

  function note(text) {
    get('note').textContent = text;
    get('note').hidden = !text;
  }
  /* Something to know, which goes away by itself. */
  function hint(text) {
    note(text);
    setTimeout(function () { if (get('note').textContent === text) note(''); }, 6000);
  }
  /* Nothing on a page says that there is a menu, so it is said once on each device. */
  function tellOfMenu() {
    if (app.recall('told', '')) return;
    app.keep('told', 'yes');
    hint(app.isTv ? 'Press OK for the menu' : 'Tap the middle of the page for the menu');
  }
  /* The comic may have been read on somewhere else since. Goes there, or else calls `done`. */
  function catchUp(done) {
    active = Date.now();
    if (!comic || saving) return done();
    var mine = turn;
    var id = comic.id;
    app.ask('GET', '/comic/' + id, null, function (status, text) {
      if (mine !== turn || !comic || comic.id !== id) return;
      if (status !== 200) return done();
      var there = JSON.parse(text).page;
      // The first page is where a finished comic begins again.
      if (!there || there === comic.page || (there >= page && there < page + onScreen)) return done();
      comic.page = there;
      closeEnd();
      panel = 0;
      show(there, false, true);
      setTimeout(function () { hint('You read on to page ' + (there + 1) + ' on another device'); }, 500);
    });
  }
  /* Calls `act`, but looks first where the comic is now if nothing was done here for a while. */
  function afterRest(act) {
    var rested = Date.now() - active > 60000;
    active = Date.now();
    if (rested) catchUp(act); else act();
  }

  /* Shows the same place again, after the view or the screen changed. */
  function refresh() {
    stay = mode === 'wide' && stage.scrollHeight ? stage.scrollTop / stage.scrollHeight : null;
    if (mode === 'panels' && panels[page]) showPanel(page, panel, true);
    else show(page, false, true);
  }
  function failed(n, again) {
    note('Page ' + (n + 1) + ' did not arrive. Trying again…');
    var mine = turn;
    app.ask('GET', '/comic/' + comic.id, null, function (status) {
      if (mine !== turn || !comic) return;
      if (status === 401) return app.go('');
      setTimeout(function () { if (mine === turn && comic) again(); }, 3000);
    });
  }

  // ---- The place, kept on the computer ----

  var saving = null;
  function savePlace(after) {
    clearTimeout(saving && saving.timer);
    var id = comic.id;
    var last = page + onScreen >= comic.pages ? comic.pages - 1 : page;
    comic.page = last;
    saving = {
      send: function () {
        clearTimeout(saving.timer);
        saving = null;
        app.ask('POST', '/place/' + id, String(last), function () {});
      }
    };
    saving.timer = setTimeout(saving.send, after);
  }
  function saveNow() { if (saving) saving.send(); }
  window.addEventListener('pagehide', saveNow);
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) saveNow(); else catchUp(function () {});
  });

  // ---- The menu and the end ----

  function isMenuOpen() { return !get('menu').hidden; }
  function openMenu() {
    get('menu').hidden = false;
    drawMenu();
    var first = get('choices').querySelector('button');
    if (first) first.focus();
  }
  function closeMenu() {
    get('menu').hidden = true;
    if (document.activeElement) document.activeElement.blur();
  }
  function drawMenu() {
    if (!isMenuOpen()) return;
    get('title').textContent = comic.title;
    get('count').textContent = 'Page ' + (page + 1) + ' of ' + comic.pages +
      (mode === 'panels' && panels[page] ? ', panel ' + (panel + 1) + ' of ' + panels[page].length : '');
    get('menu').className = rtl ? 'rtl' : '';
    get('done').style.width = (page + onScreen) / comic.pages * 100 + '%';
    var choices = get('choices');
    // The focus stays on the same button when they are made again.
    var before = Array.prototype.indexOf.call(choices.children, document.activeElement);
    choices.textContent = '';
    var add = function (text, action, on) { choices.appendChild(app.button(text, action, on)); };
    var gap = function () { choices.appendChild(app.make('span', 'gap')); };
    var jump = function (by) {
      return function () { show(Math.max(0, Math.min(page + by, comic.pages - 1))); };
    };
    var view = function (name) {
      return function () { mode = name; chosen = true; app.keep('mode', name); panel = 0; refresh(); };
    };
    add('Go on reading', closeMenu);
    add('Library', function () { app.back(); });
    gap();
    add('10 back', jump(-10));
    add('10 on', jump(10));
    gap();
    add('Panel by panel', view('panels'), mode === 'panels');
    add('Whole page', view('page'), mode === 'page');
    if (landscape()) add('Two pages', view('two'), mode === 'two');
    add('Large', view('wide'), mode === 'wide');
    gap();
    add('E-ink look', function () {
      app.setLook(app.look === 'paper' ? 'color' : 'paper');
      refresh();
    }, app.look === 'paper');
    add('Right to left', function () {
      rtl = !rtl;
      app.keep('rtl-' + comic.id, rtl ? 'yes' : 'no');
      panels = {};
      panel = 0;
      show(page, false, true);
      drawMenu();
    }, rtl);
    var root = document.documentElement;
    var fill = root.requestFullscreen || root.webkitRequestFullscreen;
    if (fill) {
      var full = document.fullscreenElement || document.webkitFullscreenElement;
      add('Full screen', function () {
        if (full) (document.exitFullscreen || document.webkitExitFullscreen).call(document);
        else fill.call(root);
      }, full);
    }
    if (before >= 0 && choices.children[before]) choices.children[before].focus();
  }
  get('track').onclick = function (event) {
    var area = get('track').getBoundingClientRect();
    var part = (event.clientX - area.left) / area.width;
    if (rtl) part = 1 - part;
    show(Math.max(0, Math.min(Math.floor(part * comic.pages), comic.pages - 1)));
  };

  function theEnd() {
    page = comic.pages - onScreen;
    savePlace(0);
    get('end').hidden = false;
    get('end-note').textContent = comic.next ? 'Next: ' + comic.next.title : comic.title;
    var choices = get('end-choices');
    choices.textContent = '';
    if (comic.next) {
      var next = comic.next.id;
      choices.appendChild(app.button('Read the next one', function () { app.go('read/' + next, true); }));
    }
    choices.appendChild(app.button('Library', function () { app.back(); }));
    choices.appendChild(app.button('Back to the last page', closeEnd));
    choices.querySelector('button').focus();
  }
  function closeEnd() { get('end').hidden = true; }

  // ---- Opening and leaving ----

  app.read = function (id) {
    app.show('reader');
    app.keys = pressed;
    sheet.textContent = '';
    note('Opening…');
    var mine = turn += 1;
    app.ask('GET', '/comic/' + encodeURIComponent(id), null, function (status, text) {
      if (mine !== turn) return;
      if (status === 401) return app.go('', true);
      if (status !== 200) return note(text || 'Your computer does not answer.');
      comic = JSON.parse(text);
      rtl = app.recall('rtl-' + comic.id, comic.rtl ? 'yes' : 'no') === 'yes';
      shapes = {};
      panels = {};
      panel = 0;
      page = comic.page;
      chosen = false;
      stay = null;
      active = Date.now();
      mode = app.recall('mode', app.isTv ? 'panels' : 'page');
      findFormat(function () { if (mine === turn && comic) show(comic.page, false, true); });
    });
  };
  app.leaveReader = function () {
    saveNow();
    turn += 1;
    comic = null;
    pictures = {};
    sheet.textContent = '';
    note('');
    get('menu').hidden = true;
    closeEnd();
  };

  // ---- Remote control and keys ----

  function pressed(event) {
    var code = event.keyCode;
    var over = !get('end').hidden ? get('end') : isMenuOpen() ? get('menu') : null;
    if (app.isBack(code) || code === 8) {
      if (over === get('menu')) closeMenu();
      else if (over) closeEnd();
      else app.back();
      return true;
    }
    if (over) {
      if (code >= 37 && code <= 40) { app.move(over, code); return true; }
      return false;
    }
    if (!comic) return false;
    switch (code) {
      case 39: afterRest(rtl ? backward : forward); break;
      case 37: afterRest(rtl ? forward : backward); break;
      case 40: case 32: case 34: afterRest(forward); break;
      case 38: case 33: afterRest(backward); break;
      // Fast forward and rewind, and the channel keys: whole pages.
      case 417: case 427: nextPage(); break;
      case 412: case 428: previousPage(); break;
      case 13: openMenu(); break;
      default: return false;
    }
    return true;
  }

  // ---- Touch and mouse ----

  function isZoomed() { return window.visualViewport && window.visualViewport.scale > 1.05; }
  stage.addEventListener('click', function (event) {
    if (!comic || isZoomed()) return;
    if (isMenuOpen()) return closeMenu();
    var at = event.clientX / window.innerWidth;
    if (at > 0.35 && at < 0.65) openMenu();
    else afterRest((at >= 0.65) !== rtl ? forward : backward);
  });
  var finger = null;
  stage.addEventListener('touchstart', function (event) {
    var one = event.touches.length === 1 && !isZoomed();
    finger = one ? { x: event.touches[0].clientX, y: event.touches[0].clientY } : null;
  });
  stage.addEventListener('touchend', function (event) {
    if (!finger || !comic || !event.changedTouches.length) return;
    var x = event.changedTouches[0].clientX - finger.x;
    var y = event.changedTouches[0].clientY - finger.y;
    finger = null;
    if (Math.abs(x) < 50 || Math.abs(x) < Math.abs(y) * 1.5) return;
    // The page is pulled away towards the finger.
    afterRest((x < 0) !== rtl ? nextPage : function () { previousPage(); });
  });

  var resized = null;
  window.addEventListener('resize', function () {
    clearTimeout(resized);
    resized = setTimeout(function () { if (comic) refresh(); }, 250);
  });
})();
