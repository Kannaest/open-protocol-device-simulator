// Independent MT Focus TCP client. No npm dependencies.
import net from 'node:net';
import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';

const digits = (value, width) => {
  const text = String(value);
  if (!/^\d+$/.test(text) || text.length > width) throw Error(`Invalid ${width}-digit number: ${value}`);
  return text.padStart(width, '0');
};
const number = (buffer, start, width) => {
  const text = buffer.subarray(start, start + width).toString('ascii');
  if (text.length !== width || !/^\d+$/.test(text)) throw Error(`Invalid numeric field at byte ${start}`);
  return Number(text);
};

export function frame(mid, revision = 1, data = '') {
  const payload = Buffer.from(data, 'utf8');
  return Buffer.concat([Buffer.from(`${digits(20 + payload.length, 4)}${digits(mid, 4)}${digits(revision, 3)}         `), payload, Buffer.from([0])]);
}

export class Frames {
  buffer = Buffer.alloc(0);
  push(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    const messages = [];
    let end;
    while ((end = this.buffer.indexOf(0)) >= 0) {
      const bytes = this.buffer.subarray(0, end);
      this.buffer = this.buffer.subarray(end + 1);
      if (bytes.length < 20 || number(bytes, 0, 4) !== bytes.length) throw Error('Invalid Open Protocol frame length');
      messages.push({ mid: number(bytes, 4, 4), revision: number(bytes, 8, 3), data: bytes.subarray(20), bytes });
    }
    if (this.buffer.length > 9999) throw Error('Unterminated Open Protocol frame');
    return messages;
  }
}

export function pids(buffer, count, offset) {
  const fields = [];
  for (let i = 0; i < count; i++) {
    const id = number(buffer, offset, 5);
    const length = number(buffer, offset + 5, 3);
    const type = number(buffer, offset + 8, 2);
    const unit = number(buffer, offset + 10, 3);
    const step = number(buffer, offset + 13, 4);
    offset += 17;
    if (offset + length > buffer.length) throw Error(`Truncated PID ${id}`);
    const raw = buffer.subarray(offset, offset + length).toString('utf8');
    let value = raw;
    if ([2, 6, 90].includes(type)) {
      if (type === 90 && (length !== 12 || !/^-?\d+\.\d{3}e[+-]\d{2,3}$/i.test(raw))) throw Error(`Invalid scientific PID ${id}: ${raw}`);
      if (type !== 90 && !/^-?\d+$/.test(raw)) throw Error(`Invalid integer PID ${id}`);
      value = Number(raw);
      if (!Number.isFinite(value)) throw Error(`Non-finite PID ${id}`);
    }
    fields.push({ id, type, unit, step, raw, value });
    offset += length;
  }
  if (offset !== buffer.length) throw Error('PID count/length does not consume payload');
  return fields;
}

export function operation(overall, object) {
  assert.equal(overall.mid, 1201);
  assert.equal(object.mid, 1202);
  assert.equal(overall.revision, 1);
  assert.equal(object.revision, 1);
  const a = overall.data, b = object.data;
  assert.equal(number(a, 0, 3), 2);
  assert.equal(number(b, 0, 3), 2);
  assert.equal(number(a, 3, 3), 1);
  assert.equal(number(b, 3, 3), 2);
  const id = number(a, 6, 10);
  assert.equal(number(b, 6, 10), id);
  assert.match(a.subarray(16, 35).toString(), /^\d{4}-\d{2}-\d{2}:\d{2}:\d{2}:\d{2}$/);
  const ok = number(a, 35, 1);
  assert.ok(ok === 0 || ok === 1);
  assert.equal(number(a, 36, 2), 0);
  assert.equal(number(a, 38, 3), 1);
  assert.equal(number(a, 41, 4), number(b, 16, 4));
  assert.equal(number(a, 45, 1), ok);
  pids(a, number(a, 46, 3), 49);
  const fields = pids(b, number(b, 20, 3), 23);
  const get = id => {
    const matches = fields.filter(f => f.id === id && f.step === 0);
    assert.equal(matches.length, 1, `Expected one PID ${id} for step zero`);
    return matches[0];
  };
  assert.equal(get(30200).value, id);
  assert.equal(get(30202).value, ok ? 1 : 3);
  const torque = get(30237);
  const scale = new Map([[1, 1], [3, 0.01], [12, 0.001], [90, 0.001]]).get(torque.unit);
  assert.ok(scale !== undefined, `Unsupported torque unit ${torque.unit}`);
  const angle = get(30238);
  assert.equal(angle.unit, 50);
  return { id, ok: Boolean(ok), torqueNm: torque.value * scale, angle: angle.value, fields };
}

export class Client {
  constructor(socket, timeout = 4000) {
    this.socket = socket;
    this.timeout = timeout;
    this.queue = [];
    this.waiter = null;
    this.failure = null;
    const decoder = new Frames();
    socket.on('data', chunk => {
      try { this.queue.push(...decoder.push(chunk)); this.wake(); }
      catch (error) { this.fail(error); }
    });
    socket.on('error', error => this.fail(error));
    socket.on('close', () => this.fail(Error('TCP connection closed')));
  }
  static async connect(host, port) {
    const socket = net.createConnection({ host, port });
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => { socket.destroy(); reject(Error('TCP connect timeout')); }, 4000);
      socket.once('connect', () => { clearTimeout(timer); resolve(); });
      socket.once('error', error => { clearTimeout(timer); reject(error); });
    });
    return new Client(socket);
  }
  fail(error) { this.failure = error; this.wake(); }
  wake() {
    if (this.waiter && (this.queue.length || this.failure)) {
      const waiter = this.waiter; this.waiter = null; clearTimeout(waiter.timer);
      if (this.queue.length) waiter.resolve(this.queue.shift()); else waiter.reject(this.failure);
    }
  }
  read() {
    if (this.queue.length) return Promise.resolve(this.queue.shift());
    if (this.failure) return Promise.reject(this.failure);
    if (this.waiter) throw Error('Concurrent reads are unsupported');
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { this.waiter = null; reject(Error('Timed out waiting for controller')); }, this.timeout);
      this.waiter = { resolve, reject, timer };
    });
  }
  send(mid, revision = 1, data = '') { this.socket.write(frame(mid, revision, data)); }
  async expect(mid) {
    const response = await this.read();
    assert.equal(response.mid, mid, `Expected MID ${mid}, got ${response.mid}: ${response.data.toString()}`);
    return response;
  }
  async command(mid, data = '', revision = 1) {
    this.send(mid, revision, data);
    const ack = await this.expect(5);
    assert.equal(ack.data.toString(), digits(mid, 4), 'MT Focus ACK must echo the request MID');
  }
  close() { this.socket.destroy(); }
}

export async function handshake(client, revision) {
  client.send(1, revision);
  const reply = await client.expect(2);
  assert.equal(reply.revision, revision);
  if (revision === 6) {
    assert.equal(reply.bytes.length, 221);
    assert.equal(reply.bytes.subarray(163, 173).toString(), '1000411030');
    assert.equal(reply.bytes.subarray(179, 191).toString(), '140000000001');
    assert.equal(reply.bytes.subarray(191, 193).toString(), '15');
  }
}

export async function controllerStartup(client) {
  await handshake(client, 6);
  await client.command(224, '022');
  await client.command(8, '003500200');
  const job = await client.expect(35);
  assert.equal(job.revision, 2);
  assert.equal(job.data.subarray(0, 6).toString(), '010000');
  client.send(9999, 0);
  await client.expect(9999);
}

export async function run({ host = '127.0.0.1', port = 4545, api = 'http://127.0.0.1:8081' } = {}) {
  const client = await Client.connect(host, port);
  const post = async (path, data, expected = 200) => {
    const response = await fetch(`${api}${path}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(data), signal: AbortSignal.timeout(5000) });
    const body = await response.text();
    assert.equal(response.status, expected, `${path}: ${body}`);
    return body;
  };
  try {
    await controllerStartup(client);
    console.log('PASS MT Focus startup, job subscription, keepalive');
    await client.command(9, '003500000');
    await client.command(18, '001');
    await client.command(8, `120100131${'0'.repeat(30)}1`);
    // A previous run may have left one latest result for immediate replay.
    // A keepalive response marks the end of the synchronous subscription replies.
    client.send(9999);
    let response = await client.read();
    if (response.mid === 1201) { operation(response, await client.expect(1202)); response = await client.read(); }
    assert.equal(response.mid, 9999);
    await client.command(224, '008');
    await post('/simulate/tightening', { torque: 0.125, angle: 40, ok: true }, 409);
    await client.command(225, '008');
    let previousId = -1;
    for (const ok of [true, false]) {
      await post('/simulate/tightening', { torque: 0.125, angle: 40, ok });
      const result = operation(await client.expect(1201), await client.expect(1202));
      assert.equal(result.ok, ok);
      // The existing FSM varies measurements by +/-5% around the API target.
      // Bounds also allow rounding to the device's three decimal mantissa.
      assert.ok(result.torqueNm >= 0.1187 && result.torqueNm <= 0.1313);
      assert.ok(result.angle >= 37.99 && result.angle <= 42.01);
      assert.ok(result.id > previousId); previousId = result.id;
      client.send(1203); // Device ignores this ACK; no ACK loop.
      console.log(`PASS ${ok ? 'OK' : 'NOK'} result ${result.id}: ${result.torqueNm} Nm, ${result.angle} degrees`);
    }
    await client.command(9, '120100000');
    await post('/simulate/tightening', { torque: 0.125, angle: 40, ok: true });
    client.send(9999); await client.expect(9999); // Any leaked result fails this assertion.
    console.log('PASS unsubscribe suppresses results');
    client.close();
    const reconnected = await Client.connect(host, port);
    try { await handshake(reconnected, 6); console.log('PASS revision-6 reconnect and identity offsets'); }
    finally { reconnected.close(); }
  } finally { client.close(); }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2), options = {};
  for (let i = 0; i < args.length; i += 2) {
    if (!['--host', '--port', '--api'].includes(args[i]) || !args[i + 1]) throw Error('Usage: node tools/mt-focus-mock.mjs [--host IP] [--port 4545] [--api http://IP:8081]');
    options[args[i].slice(2)] = args[i] === '--port' ? Number(args[i + 1]) : args[i + 1];
  }
  run(options).catch(error => { console.error(error); process.exitCode = 1; });
}
