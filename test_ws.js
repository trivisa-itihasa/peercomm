const WebSocket = require('ws');

async function sleep(ms) {
  return new Promise(r => setTimeout(r, ms));
}

async function test() {
  console.log('Connecting peer1...');
  const ws1 = new WebSocket('ws://localhost:3000/ws');
  await new Promise((resolve, reject) => {
    ws1.once('open', resolve);
    ws1.once('error', reject);
  });

  ws1.send(JSON.stringify({type:'join',room_id:'testroom',peer_id:'peer1'}));
  ws1.on('message', (m) => console.log('Peer1 received:', m.toString()));

  await sleep(500);

  console.log('Connecting peer2...');
  const ws2 = new WebSocket('ws://localhost:3000/ws');
  await new Promise((resolve, reject) => {
    ws2.once('open', resolve);
    ws2.once('error', reject);
  });

  ws2.send(JSON.stringify({type:'join',room_id:'testroom',peer_id:'peer2'}));
  ws2.on('message', (m) => console.log('Peer2 received:', m.toString()));

  await sleep(1000);

  console.log('Peer1 sending signal to peer2...');
  ws1.send(JSON.stringify({
    type:'signal',
    room_id:'testroom',
    target_peer_id:'peer2',
    payload:{type:'offer',sdp:'v=0\r\nfake sdp'}
  }));

  await sleep(500);

  ws1.close();
  ws2.close();
  console.log('Test done');
}

test().catch(e => {
  console.error(e);
  process.exit(1);
});
