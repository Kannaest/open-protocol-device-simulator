// Tests the independent client against deterministic fixtures, NOT the Rust server.
import test from 'node:test';
import assert from 'node:assert/strict';
import net from 'node:net';
import http from 'node:http';
import { once } from 'node:events';
import { frame, Frames, pids, operation, run } from './mt-focus-mock.mjs';

const decode = bytes => new Frames().push(bytes)[0];
function resultFixture(id = 42, ok = true) {
  const identifier = String(id).padStart(10, '0');
  const overall = ['002', '001', identifier, '2025-01-15:10:30:45', ok ? '1' : '0', '00', '001', '0001', ok ? '1' : '0', '000'].join('');
  // Fixed PID layouts independently transcribed from the specification tables.
  const object = ['002', '002', identifier, '0001', '004',
    '30200011020000000', String(id).padStart(11, '0'),
    '30202001020000000', ok ? '1' : '3',
    '30237012900900000', '0001.250e+02',
    '30238012900500000', '0004.000e+01'].join('');
  return [frame(1201, 1, overall), frame(1202, 1, object)];
}

test('sample requests have exact framing including NUL and byte length', () => {
  assert.equal(frame(8, 1, '003500200').toString(), '00290008001         003500200\0');
  assert.equal(frame(224, 1, '022').toString(), '00230224001         022\0');
  assert.equal(frame(9, 1, '120100000').toString(), '00290009001         120100000\0');
  assert.equal(frame(8, 1, `120100131${'0'.repeat(30)}1`).length, 61);
});

test('TCP segmentation, coalescing, UTF-8 byte lengths and malformed lengths', () => {
  const decoder = new Frames();
  const bytes = Buffer.concat([frame(2, 1, 'Mäe'), frame(5, 1, '0008')]);
  const received = [];
  for (const byte of bytes) received.push(...decoder.push(Buffer.from([byte])));
  assert.equal(received[0].data.toString(), 'Mäe');
  assert.equal(received[1].mid, 5);
  assert.equal(new Frames().push(bytes).length, 2);
  assert.throws(() => decode(Buffer.from('00210005001         \0')), /length/);
  assert.throws(() => new Frames().push(Buffer.alloc(10000, 32)), /Unterminated/);
});

test('independent PID fixtures decode mNm, angle, OK and NOK', () => {
  for (const ok of [true, false]) {
    const [a, b] = resultFixture(42, ok).map(decode);
    const value = operation(a, b);
    assert.equal(value.ok, ok);
    assert.equal(value.id, 42);
    assert.equal(value.torqueNm, 0.125);
    assert.equal(value.angle, 40);
  }
});

test('PID parser rejects truncation, surplus bytes, count errors and malformed numbers', () => {
  const [, object] = resultFixture().map(decode);
  assert.throws(() => pids(object.data.subarray(0, -1), 4, 23), /Truncated/);
  assert.throws(() => pids(object.data, 3, 23), /count/);
  assert.throws(() => pids(Buffer.from('30237012900900000not-a-number'), 1, 0), /scientific/);
  assert.throws(() => operation(decode(resultFixture(41)[0]), object));
  const utf8 = Buffer.concat([Buffer.from('30208004040000000'), Buffer.from('Mäe')]);
  assert.equal(pids(utf8, 1, 0)[0].value, 'Mäe');
});

test('complete client scenario against a local scripted reference peer', async () => {
  let enabled = true, resultId = 40, active = null;
  const seen = [];
  const peerErrors = [];
  const sockets = new Set();
  const tcp = net.createServer(socket => {
    sockets.add(socket); socket.on('close', () => sockets.delete(socket));
    const decoder = new Frames();
    let subscribed = false;
    socket.on('data', chunk => {
      try {
        for (const message of decoder.push(chunk)) {
          const text = message.data.toString();
          seen.push([message.mid, message.revision, text]);
          switch (message.mid) {
            case 1: {
              {
                const data = Buffer.alloc(201, 32);
                data.write('1000411030', 143); data.write('140000000001', 159); data.write('15', 171);
                socket.write(frame(2, 6, data));
              }
              break;
            }
            case 8:
              socket.write(frame(5, 1, '0008'));
              if (text.startsWith('0035')) socket.write(frame(35, 2, '01000002003 040000050000062025-01-15:10:30:45'));
              else { assert.equal(text, `120100131${'0'.repeat(30)}1`); subscribed = true; active = socket; }
              break;
            case 9:
              if (text.startsWith('1201')) { subscribed = false; active = null; }
              socket.write(frame(5, 1, '0009')); break;
            case 224:
              if (text === '008') enabled = false;
              socket.write(frame(5, 1, '0224')); break;
            case 225:
              enabled = true; socket.write(frame(5, 1, '0225')); break;
            case 18:
              socket.write(frame(5, 1, String(message.mid).padStart(4, '0'))); break;
            case 1203: break;
            case 9999: socket.write(frame(9999)); break;
            default: throw Error(`Unexpected client MID ${message.mid}`);
          }
        }
      } catch (error) { peerErrors.push(error); console.error(error); socket.destroy(); }
    });
    socket.on('error', error => peerErrors.push(error));
  });
  const api = http.createServer(async (request, response) => {
    try {
      assert.equal(request.url, '/simulate/tightening');
      let body = ''; for await (const chunk of request) body += chunk;
      const payload = JSON.parse(body);
      response.writeHead(enabled ? 200 : 409, { 'content-type': 'application/json' });
      response.end(JSON.stringify({ success: enabled }));
      if (enabled && active) {
        const [a, b] = resultFixture(++resultId, payload.ok);
        // Deliberately split one message and coalesce the rest with another.
        active.write(a.subarray(0, 7)); active.write(Buffer.concat([a.subarray(7), b]));
      }
    } catch (error) { peerErrors.push(error); response.destroy(); }
  });
  tcp.listen(0, '127.0.0.1'); api.listen(0, '127.0.0.1');
  await Promise.all([once(tcp, 'listening'), once(api, 'listening')]);
  try {
    await run({ port: tcp.address().port, api: `http://127.0.0.1:${api.address().port}` });
    assert.deepEqual(seen.slice(0, 3), [[1, 6, ''], [224, 1, '022'], [8, 1, '003500200']]);
    assert.deepEqual(peerErrors, []);
    assert.equal(seen.at(-1)[1], 6);
  } finally {
    for (const socket of sockets) socket.destroy();
    tcp.close(); api.closeAllConnections(); api.close();
  }
});
