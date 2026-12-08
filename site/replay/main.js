// The replay page: plays the round of the link, with sound, and can save it as a video.

import { JINGLES } from './data.gen.js';
import { W, H } from './lcd.js';
import { decode, Replay, TOTAL } from './director.js';

const DEMO = '17202D161T343K3X4C5G5U7V7W939DAHALBKCHEEFOGFGUHXIQIRJHLDL7MGNROPQ7Q2RPSSUTVWW1XXXUYCYR00000000';
const SCALE = 4;
const DT = 1 / 30;
const PAPER = [183, 196, 178];
const INK = [24, 30, 24];
const LED = { green: '#35c759', orange: '#ff9f0a', red: '#ff453a', off: '#555' };

const $ = (id) => document.getElementById(id);
const canvas = $('lcd');
const ctx = canvas.getContext('2d');
canvas.width = W * SCALE;
canvas.height = H * SCALE;
const small = document.createElement('canvas');
small.width = W;
small.height = H;
const sctx = small.getContext('2d');
const image = sctx.createImageData(W, H);

let data = null;
let replay = null;
let playing = false;
let last = 0;
let acc = 0;
let audio = null;
let recorder = null;

// ---------------------------------------------------------------- sound (the game's jingles)
// Like the game's sound thread: one jingle at a time, the newest request waits for its end.
const sound = {
  until: 0,
  pending: 0,
  timer: 0,
  on: true,
  ensure() {
    if (!audio) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return null;
      audio = new AC();
      audio.master = audio.createGain();
      audio.master.connect(audio.destination);
      audio.tape = audio.createMediaStreamDestination ? audio.createMediaStreamDestination() : null;
      if (audio.tape) audio.master.connect(audio.tape);
    }
    if (audio.state === 'suspended') audio.resume();
    return audio;
  },
  request(n) {
    if (!audio || (!this.on && !recorder)) return;
    const now = audio.currentTime;
    if (now >= this.until) this.start(n, now);
    else {
      this.pending = n;
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        const p = this.pending;
        this.pending = 0;
        if (p && playing) this.start(p, Math.max(audio.currentTime, this.until));
      }, (this.until - now) * 1000);
    }
  },
  start(n, at) {
    let t = at + 0.01;
    for (const [freq, seconds, volume] of JINGLES[n] || []) {
      const osc = audio.createOscillator();
      const gain = audio.createGain();
      osc.type = 'square';
      osc.frequency.value = freq;
      gain.gain.value = 0.1 * (volume / 100);
      osc.connect(gain).connect(audio.master);
      osc.start(t);
      osc.stop(t + seconds - 0.004);
      t += seconds;
    }
    this.until = t;
  },
  stop() {
    clearTimeout(this.timer);
    this.pending = 0;
    this.until = 0;
  },
};

// ---------------------------------------------------------------- picture
function show() {
  replay.draw();
  const px = image.data;
  const lcd = replay.lcd;
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const c = lcd.get(x, y) ? INK : PAPER;
      const i = 4 * (y * W + x);
      px[i] = c[0];
      px[i + 1] = c[1];
      px[i + 2] = c[2];
      px[i + 3] = 255;
    }
  }
  sctx.putImageData(image, 0, 0);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(small, 0, 0, canvas.width, canvas.height);
  $('bar').value = String(Math.min(replay.t, TOTAL));
  $('frame').style.setProperty('--led', LED[replay.led] || LED.off);
}

function newReplay() {
  sound.stop();
  replay = new Replay(data, (n) => {
    if (playing) sound.request(n);
  });
}

function seek(t) {
  const was = playing;
  playing = false;
  newReplay();
  while (replay.t < t - DT / 2 && !replay.done) replay.step(DT);
  playing = was;
  acc = 0;
  show();
}

function setPlaying(on) {
  playing = on;
  $('play').textContent = on ? '暫停' : replay && replay.done ? '重播' : '播放';
  if (on) {
    sound.ensure();
    last = performance.now();
    requestAnimationFrame(tick);
  } else sound.stop();
}

function tick(now) {
  if (!playing) return;
  acc += Math.min((now - last) / 1000, 0.25);
  last = now;
  let moved = false;
  while (acc >= DT && !replay.done) {
    replay.step(DT);
    acc -= DT;
    moved = true;
  }
  if (moved) show();
  if (replay.done) {
    setPlaying(false);
    if (recorder) finishRecording();
    return;
  }
  requestAnimationFrame(tick);
}

// ---------------------------------------------------------------- video
function videoType() {
  if (!window.MediaRecorder || !canvas.captureStream) return null;
  const types = ['video/mp4;codecs=avc1.42E01E,mp4a.40.2', 'video/mp4', 'video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm'];
  return types.find((t) => MediaRecorder.isTypeSupported(t)) || null;
}

function startRecording() {
  const type = videoType();
  if (!type) {
    $('video').textContent = '這個瀏覽器不能直接存影片，請改用手機內建的螢幕錄影。';
    return;
  }
  sound.ensure();
  const stream = canvas.captureStream(30);
  if (audio && audio.tape) for (const track of audio.tape.stream.getAudioTracks()) stream.addTrack(track);
  const chunks = [];
  recorder = new MediaRecorder(stream, { mimeType: type, videoBitsPerSecond: 2500000 });
  recorder.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  recorder.onstop = () => {
    const ext = type.startsWith('video/mp4') ? 'mp4' : 'webm';
    const blob = new Blob(chunks, { type: type.split(';')[0] });
    const name = `fish-duel-dx-${data.scores[0]}-${data.scores[1]}.${ext}`;
    const url = URL.createObjectURL(blob);
    const box = $('video');
    box.textContent = '';
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.className = 'button';
    a.textContent = `下載影片（${(blob.size / 1048576).toFixed(1)} MB）`;
    box.append(a);
    const file = new File([blob], name, { type: blob.type });
    if (navigator.canShare && navigator.canShare({ files: [file] })) {
      const b = document.createElement('button');
      b.textContent = '分享';
      b.onclick = () => navigator.share({ files: [file], title: '釣魚對決 DX 回放' }).catch(() => {});
      box.append(b);
    }
    recorder = null;
    $('record').disabled = false;
    window.__video = { size: blob.size, type: blob.type };
  };
  $('record').disabled = true;
  $('video').textContent = `錄製中，要播完整段（約 ${Math.round(TOTAL)} 秒），請讓這個畫面開著…`;
  seek(0);
  recorder.start(1000);
  setPlaying(true);
}

function finishRecording() {
  // a little longer so the last picture and tone are on the film
  setTimeout(() => recorder && recorder.state !== 'inactive' && recorder.stop(), 600);
}

// ---------------------------------------------------------------- page
function load() {
  const frag = location.hash.replace(/^#/, '');
  const d = decode(frag);
  $('demo').href = '#' + DEMO;
  if (!frag || d.error) {
    $('player').hidden = true;
    $('empty').hidden = false;
    $('why').textContent = frag ? '這個連結不完整或已經損壞，請重新掃描主機上的 QR code。' : '';
    return;
  }
  data = d;
  $('player').hidden = false;
  $('empty').hidden = true;
  $('bar').max = String(TOTAL);
  const fish = [0, 0];
  for (const e of d.events) if (e.kind <= 3) fish[e.p] += 1;
  const who = d.scores[0] > d.scores[1] ? 'P1 獲勝' : d.scores[1] > d.scores[0] ? 'P2 獲勝' : '平手';
  $('summary').textContent = `${who}　P1 ${d.scores[0]} 分（${fish[0]} 條）　P2 ${d.scores[1]} 分（${fish[1]} 條）`;
  setPlaying(false);
  seek(0);
  $('play').textContent = '播放';
}

$('play').onclick = () => {
  if (replay.done) seek(0);
  setPlaying(!playing);
};
$('bar').oninput = (e) => {
  if (recorder) return;
  seek(Number(e.target.value));
};
$('sound').onchange = (e) => {
  sound.on = e.target.checked;
  if (!sound.on) sound.stop();
};
$('record').onclick = startRecording;
window.addEventListener('hashchange', load);
// for tests: the replay and a way to jump
window.__replay = {
  get replay() {
    return replay;
  },
  seek,
  TOTAL,
};
load();
