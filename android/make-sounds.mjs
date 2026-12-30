// Makes the sounds of Wave's notifications and calls, android/res/raw/*.wav.
// They are made of sums of sines, so nobody else owns them. Run it from the
// project after changing them:
//
//   node android/make-sounds.mjs
//
// A file is named after the notification channel that plays it (Sounds.java),
// and what follows the "_" is the choice in src/sounds.rs.
import { mkdirSync, writeFileSync } from "node:fs";

const RATE = 32_000;
const FOLDER = "android/res/raw";

const A = 440;
/** The pitch so many half tones above the A of 440 Hz. */
const note = (steps) => A * 2 ** (steps / 12);

/** A sound of so many seconds, to which others are added. */
class Tape {
  constructor(seconds) {
    this.samples = new Float64Array(Math.round(seconds * RATE));
  }

  /** Adds what `wave` says for each moment, from `at` on. */
  add(at, seconds, wave) {
    const first = Math.round(at * RATE);
    const last = Math.min(this.samples.length, first + Math.round(seconds * RATE));
    for (let i = first; i < last; i++) this.samples[i] += wave((i - first) / RATE);
    return this;
  }

  /** Something struck: each part is [times the pitch, how loud, seconds until it is a third as loud]. */
  strike(at, pitch, loud, parts) {
    const longest = Math.max(...parts.map(([, , fade]) => fade));
    return this.add(at, longest * 7, (t) => {
      let sum = 0;
      for (const [times, part, fade] of parts) sum += part * Math.exp(-t / fade) * Math.sin(2 * Math.PI * pitch * times * t);
      return loud * sum * Math.min(1, t / 0.003);
    });
  }

  /** A few echoes, each softer and duller than the last: the room it sounds in. */
  room(loud) {
    const dry = this.samples.slice();
    for (const [delay, back] of [[0.0297, 0.72], [0.0371, 0.7], [0.0411, 0.68], [0.0437, 0.66]]) {
      const line = new Float64Array(Math.round(delay * RATE));
      let dull = 0;
      for (let i = 0, at = 0; i < dry.length; i++, at = (at + 1) % line.length) {
        const heard = line[at];
        dull += (heard - dull) * 0.45;
        line[at] = dry[i] + dull * back;
        this.samples[i] += heard * loud / 4;
      }
    }
    return this;
  }

  /** 16-bit mono PCM as a WAV file: as loud as it can be, silent at its end. */
  wav() {
    const { samples } = this;
    const end = Math.round(0.03 * RATE);
    for (let i = 0; i < end; i++) samples[samples.length - 1 - i] *= i / end;
    const peak = samples.reduce((most, sample) => Math.max(most, Math.abs(sample)), 0);
    const file = Buffer.alloc(44 + samples.length * 2);
    file.write("RIFF", 0);
    file.writeUInt32LE(file.length - 8, 4);
    file.write("WAVEfmt ", 8);
    file.writeUInt32LE(16, 16);
    file.writeUInt16LE(1, 20);
    file.writeUInt16LE(1, 22);
    file.writeUInt32LE(RATE, 24);
    file.writeUInt32LE(RATE * 2, 28);
    file.writeUInt16LE(2, 32);
    file.writeUInt16LE(16, 34);
    file.write("data", 36);
    file.writeUInt32LE(samples.length * 2, 40);
    samples.forEach((sample, i) => file.writeInt16LE(Math.round(sample / peak * 0.85 * 32_767), 44 + i * 2));
    return file;
  }
}

const MARIMBA = [[1, 1, 0.16], [3.93, 0.28, 0.05], [9.5, 0.08, 0.02]];
const BELL = [[1, 1, 0.3], [2.76, 0.4, 0.17], [5.4, 0.16, 0.08]];
const SOFT = [[1, 1, 0.42], [2, 0.3, 0.26], [3, 0.1, 0.14]];
const WOOD = [[1, 1, 0.045], [2.6, 0.4, 0.02], [4.9, 0.2, 0.008]];

/** A drop into water: its pitch rises as the bubble closes. */
const drop = (tape, at, pitch, loud) => {
  let turn = 0;
  return tape.add(at, 0.4, (t) => {
    turn += 2 * Math.PI * pitch * (1 + 1.1 * Math.min(1, t / 0.07)) / RATE;
    return loud * Math.sin(turn) * Math.exp(-t / 0.055) * Math.min(1, t / 0.004);
  });
};

// Wave's own tune goes up and comes back, as a wave does.
const messages = {
  wave: () => new Tape(2).strike(0, note(12), 0.7, MARIMBA).strike(0.1, note(19), 1, MARIMBA).strike(0.22, note(16), 0.8, SOFT).room(0.5),
  drop: () => drop(drop(new Tape(0.7), 0, 620, 0.8), 0.13, 880, 1).room(0.6),
  chime: () => new Tape(1.6).strike(0, note(22), 0.7, BELL).strike(0.09, note(27), 0.8, BELL).strike(0.2, note(24), 0.9, BELL).strike(0.34, note(31), 0.5, BELL).room(0.6),
  tap: () => new Tape(0.5).strike(0, 950, 0.8, WOOD).strike(0.1, 1270, 1, WOOD).room(0.3),
};

const ringing = {
  wave() {
    const tape = new Tape(4);
    // Up and back, twice; the second time from higher.
    [[0, [0, 7, 12, 16, 19, 16, 12, 7]], [1.28, [5, 12, 17, 21, 24, 21, 17, 12]]].forEach(([start, steps]) =>
      steps.forEach((step, i) => tape.strike(start + i * 0.16, note(step), 0.6 + 0.4 * Math.sin(Math.PI * i / 7), MARIMBA)));
    return tape.strike(2.56, note(12), 0.8, SOFT).strike(2.56, note(19), 0.7, SOFT).room(0.5);
  },
  dawn() {
    const tape = new Tape(5);
    [[0, 3], [0.45, 10], [0.9, 15], [1.35, 19], [2.1, 22], [2.55, 19], [3, 15]].forEach(([at, step]) =>
      tape.strike(at, note(step), 0.8, SOFT).strike(at, note(step + 12), 0.15, BELL));
    return tape.room(0.7);
  },
  pulse() {
    const tape = new Tape(3.2);
    for (const start of [0, 0.96]) {
      [[0, 12], [0.16, 12], [0.32, 19], [0.56, 17]].forEach(([at, step]) =>
        tape.strike(start + at, note(step), 1, MARIMBA).strike(start + at, note(step - 12), 0.5, MARIMBA));
    }
    return tape.room(0.35);
  },
  classic() {
    const tape = new Tape(3.4);
    // A hammer between two bells.
    for (const start of [0, 1.1]) {
      for (let i = 0; i < 20; i++) tape.strike(start + i * 0.04, i % 2 ? 1320 : 1050, 0.6, [[1, 1, 0.09], [2.4, 0.5, 0.05], [4.1, 0.25, 0.03]]);
    }
    return tape.room(0.3);
  },
};

mkdirSync(FOLDER, { recursive: true });
for (const [kind, sounds] of Object.entries({ messages, ringing })) {
  for (const [name, make] of Object.entries(sounds)) {
    const file = make().wav();
    writeFileSync(`${FOLDER}/${kind}_${name}.wav`, file);
    console.log(`${kind}_${name}.wav  ${((file.length - 44) / 2 / RATE).toFixed(1)} s  ${Math.round(file.length / 1024)} KB`);
  }
}
