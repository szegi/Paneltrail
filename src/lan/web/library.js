/* Letting the device in, the library, and moving around with a remote control.
   Written for browsers of 2016 TVs and e-readers: nothing newer than ES5. */
(function () {
  'use strict';
  var agent = navigator.userAgent;
  var app = window.app = {
    isTv: /Tizen|Web0S|SMART-TV|SmartTV|NetCast|BRAVIA|GoogleTV|Android TV|AFT[A-Z]/.test(agent),
    isPaper: /Kindle|Kobo|PocketBook|tolino|BOOX/i.test(agent),
    keys: null
  };
  var get = app.get = function (id) { return document.getElementById(id); };

  // Kept on the device; some e-readers and private windows keep nothing.
  app.recall = function (name, usual) {
    try { return localStorage.getItem(name) || usual; } catch (e) { return usual; }
  };
  app.keep = function (name, value) {
    try { localStorage.setItem(name, value); } catch (e) { /* until the page is closed */ }
  };

  app.look = app.recall('look', app.isPaper ? 'paper' : 'color');
  app.setLook = function (look) {
    app.look = look;
    app.keep('look', look);
    dress();
  };
  function dress() {
    document.documentElement.className =
      (app.isTv ? 'tv ' : '') + (app.look === 'paper' ? 'paper' : '');
    get('paper').className = app.look === 'paper' ? 'on' : '';
  }

  app.ask = function (method, path, body, done) {
    var call = new XMLHttpRequest();
    call.open(method, path);
    call.onload = function () { done(call.status, call.responseText); };
    call.onerror = function () { done(0, ''); };
    call.send(body);
  };

  app.make = function (tag, name, text) {
    var made = document.createElement(tag);
    if (name) made.className = name;
    if (text) made.textContent = text;
    return made;
  };
  app.button = function (text, action, on) {
    var made = app.make('button', on ? 'on' : '', text);
    made.type = 'button';
    made.onclick = action;
    return made;
  };
  app.show = function (view) {
    ['pairing', 'library', 'reader'].forEach(function (id) { get(id).hidden = id !== view; });
  };

  // ---- Letting the device in ----

  var typed = '';
  function pairing(note) {
    typed = '';
    app.show('pairing');
    app.keys = typeDigit;
    get('pair-note').textContent = note || 'Type the code from the window on your computer.';
    drawDigits();
    var first = get('keypad').querySelector('button');
    if (first) first.focus();
  }
  function drawDigits() {
    get('digits').textContent = (typed + '······').slice(0, 6);
  }
  function digit(value) {
    if (value === '⌫') {
      typed = typed.slice(0, -1);
    } else if (typed.length < 6) {
      typed += value;
      if (typed.length === 6) pair(typed);
    }
    drawDigits();
  }
  function typeDigit(event) {
    var code = event.keyCode;
    if (code >= 48 && code <= 57) digit(String(code - 48));
    else if (code >= 96 && code <= 105) digit(String(code - 96));
    else if (code === 8) digit('⌫');
    else return false;
    return true;
  }
  function pair(code) {
    app.ask('POST', '/pair', code, function (status) {
      if (status === 200) return go('', true);
      if (status === 403) return pairing('That was not the right code. Try again.');
      if (status === 429) return pairing('Too many wrong codes. Wait half a minute.');
      pairing('Your computer does not answer. Is the window still open there?');
    });
  }
  '1234567890⌫'.split('').forEach(function (key) {
    get('keypad').appendChild(app.button(key, function () { digit(key); }));
  });

  // ---- Where we are: kept behind the #, so that every Back button works ----

  function go(place, instead) {
    // The same address again tells nobody that something changed.
    if (location.hash === '#/' + place) route();
    else if (instead) location.replace('#/' + place); else location.hash = '#/' + place;
  }
  app.go = go;
  function values(text) {
    var found = {};
    text.split('&').forEach(function (part) {
      var at = part.indexOf('=');
      if (at > 0) found[part.slice(0, at)] = decodeURIComponent(part.slice(at + 1));
    });
    return found;
  }
  function address(of) {
    return Object.keys(of).filter(function (name) { return of[name]; }).map(function (name) {
      return name + '=' + encodeURIComponent(of[name]);
    }).join('&');
  }

  var place = {};
  function route() {
    var hash = location.hash.replace(/^#\/?/, '');
    var key = /^k=([0-9a-f]+)$/.exec(hash);
    if (key) return pair(key[1]);
    if (app.leaveReader) app.leaveReader();
    if (hash.indexOf('read/') === 0) return app.read(hash.slice(5));
    place = values(hash);
    library();
  }
  app.route = route;
  app.back = function () {
    if (location.hash.length > 2) { history.back(); return true; }
    return false;
  };

  // ---- The library ----

  // For every place: what had the focus, and how many covers were there.
  var left = {};
  var entries = 0;
  var total = 0;
  var loading = false;
  var asked = 0;

  function library() {
    app.show('library');
    app.keys = null;
    entries = 0;
    total = 0;
    asked += 1;
    loading = false;
    get('covers').textContent = '';
    get('begun').textContent = '';
    get('begun').hidden = true;
    get('more').hidden = true;
    get('up').hidden = !address(place);
    get('unread').className = place.show ? 'on' : '';
    get('find').value = place.find || '';
    news('Looking through your comics…');
    more();
  }
  function news(text) {
    get('news').textContent = text || '';
    get('news').hidden = !text;
  }

  function more() {
    if (loading) return;
    loading = true;
    var number = asked;
    var here = address(place);
    app.ask('GET', '/library?from=' + entries + (here ? '&' + here : ''), null, function (status, text) {
      if (number !== asked) return;
      loading = false;
      if (status === 401) return pairing();
      if (status !== 200) {
        news(text || 'Your computer does not answer. Is the window still open there?');
        return again(number, 5000);
      }
      var shelf = JSON.parse(text);
      if (shelf.looking) return again(number, 1000);
      draw(shelf, here);
    });
  }
  function again(number, after) {
    setTimeout(function () { if (number === asked) more(); }, after);
  }

  function draw(shelf, here) {
    var title = shelf.name || 'Library';
    if (place.find) title = 'Found: ' + place.find;
    get('where').textContent = title;
    shelf.begun.forEach(function (comic) { get('begun').appendChild(goOn(comic)); });
    if (shelf.begun.length) get('begun').hidden = false;
    var covers = document.createDocumentFragment();
    shelf.entries.forEach(function (entry) { covers.appendChild(card(entry)); });
    get('covers').appendChild(covers);
    entries += shelf.entries.length;
    total = shelf.total;
    get('more').hidden = entries >= total;
    news(total ? '' : 'There is nothing here.');
    var was = left[here];
    // Back at the cover that was opened, however far down it is.
    if (was && entries < was.entries && entries < total) return more();
    if (was) {
      delete left[here];
      var link = was.link && document.querySelector('a[href="' + was.link + '"]');
      if (link) link.focus();
      window.scrollTo(0, was.scroll);
    } else if (app.isTv && !focused()) {
      var first = document.querySelector('#begun a') || document.querySelector('#covers a');
      if (first) first.focus();
    }
  }
  function focused() {
    var at = document.activeElement;
    return at && at !== document.body && at.offsetParent ? at : null;
  }

  function picture(id) {
    var made = app.make('img');
    made.alt = '';
    made.onerror = function () { made.style.visibility = 'hidden'; };
    made.src = '/cover/' + id;
    return made;
  }
  function link(to) {
    var made = app.make('a');
    made.href = '#/' + to;
    made.addEventListener('click', function () {
      left[address(place)] = {
        link: made.getAttribute('href'), entries: entries, scroll: window.pageYOffset
      };
    });
    return made;
  }
  function goOn(comic) {
    var made = link('read/' + comic.id);
    made.appendChild(picture(comic.id));
    var words = app.make('div');
    words.appendChild(app.make('b', '', comic.title));
    words.appendChild(app.make('span', '',
      comic.pages ? 'Page ' + (comic.page + 1) + ' of ' + comic.pages : 'Next issue'));
    made.appendChild(words);
    return made;
  }
  function card(entry) {
    var to = 'read/' + entry.id;
    if (entry.kind === 'folder') to = address({ at: entry.at, show: place.show });
    if (entry.kind === 'stack') to = address({ at: place.at, stack: entry.stack, show: place.show });
    var made = link(to);
    made.className = entry.kind;
    var cover = app.make('div', 'cover');
    var id = entry.kind === 'comic' ? entry.id : entry.cover;
    if (id) cover.appendChild(picture(id));
    if (entry.read) {
      var read = app.make('div', 'read');
      read.style.width = Math.round(entry.read * 100) + '%';
      cover.appendChild(read);
    }
    made.appendChild(cover);
    made.appendChild(app.make('div', 'name', entry.title || entry.name));
    if (entry.comics) made.appendChild(app.make('div', 'many', entry.comics + (entry.comics === 1 ? ' comic' : ' comics')));
    return made;
  }

  get('up').onclick = function () { app.back(); };
  get('more').onclick = more;
  get('paper').onclick = function () { app.setLook(app.look === 'paper' ? 'color' : 'paper'); };
  get('unread').onclick = function () {
    go(address({ at: place.at, stack: place.stack, find: place.find, show: place.show ? '' : 'unread' }), true);
  };
  get('finder').onsubmit = function (event) {
    event.preventDefault();
    get('find').blur();
    go(address({ find: get('find').value.trim(), show: place.show }));
  };
  window.addEventListener('scroll', function () {
    var rest = document.documentElement.scrollHeight - window.pageYOffset - window.innerHeight;
    if (!get('library').hidden && !loading && entries < total && rest < window.innerHeight) more();
  });

  // ---- The remote control ----

  /* Moves the focus to the nearest link or button in a direction. */
  app.move = function (within, code) {
    var all = within.querySelectorAll('a, button, input');
    var from = document.activeElement;
    if (!within.contains(from) || !from.offsetParent) {
      for (var i = 0; i < all.length; i++) {
        if (all[i].offsetParent) { all[i].focus(); return; }
      }
      return;
    }
    var a = from.getBoundingClientRect();
    var best = null;
    var least = Infinity;
    for (var j = 0; j < all.length; j++) {
      var to = all[j];
      if (to === from || !to.offsetParent) continue;
      var b = to.getBoundingClientRect();
      var ahead, aside;
      if (code === 37 || code === 39) {
        ahead = code === 39 ? b.left - a.right : a.left - b.right;
        // Only what is in the same row.
        aside = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0 ? 0 : Infinity;
      } else {
        ahead = code === 40 ? b.top - a.bottom : a.top - b.bottom;
        aside = Math.max(0, Math.max(a.left, b.left) - Math.min(a.right, b.right)) +
          Math.abs(a.left + a.right - b.left - b.right) / 20;
      }
      if (ahead < -8) continue;
      var far = ahead * 3 + aside;
      if (far < least) { least = far; best = to; }
    }
    if (!best) {
      if (code === 38) window.scrollTo(0, 0);
      return;
    }
    best.focus();
    if (best.scrollIntoView && within === get('library')) {
      var place = best.getBoundingClientRect();
      var middle = place.top + place.height / 2 - window.innerHeight / 2;
      window.scrollBy(0, middle);
    }
  };

  // Back on the remote control of Samsung, of LG, and Escape.
  app.isBack = function (code) { return code === 10009 || code === 461 || code === 27; };

  document.addEventListener('keydown', function (event) {
    var code = event.keyCode;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (app.keys && app.keys(event)) { event.preventDefault(); return; }
    if (!get('reader').hidden) return;
    var typing = document.activeElement === get('find');
    if (app.isBack(code) || (code === 8 && !typing)) {
      if (app.back()) event.preventDefault();
    } else if (code >= 37 && code <= 40 && !(typing && (code === 37 || code === 39))) {
      event.preventDefault();
      app.move(get(get('pairing').hidden ? 'library' : 'pairing'), code);
    }
  });

  window.addEventListener('hashchange', route);
  dress();
  // The other script has to be there first.
  window.addEventListener('DOMContentLoaded', route);
})();
