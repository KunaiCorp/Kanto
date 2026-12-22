// Proxy HTTP de test (CONNECT) pour Kanto : exige une authentification Basic si PROXY_AUTH=user:pass,
// journalise chaque demande sur la sortie. Usage : node tools/test-proxy.mjs <port>
import http from 'node:http';
import net from 'node:net';

const Port = Number(process.argv[2] ?? 38080);
const Auth = process.env.PROXY_AUTH ? 'Basic ' + Buffer.from(process.env.PROXY_AUTH).toString('base64') : null;

function Allowed(Req) {
  return !Auth || Req.headers['proxy-authorization'] === Auth;
}

const Server = http.createServer((Req, Res) => {
  // requêtes HTTP simples : non utilisées par Kanto (tout est en HTTPS)
  console.log(`HTTP ${Req.method} ${Req.url} refusé`);
  Res.writeHead(501); Res.end();
});

Server.on('connect', (Req, Client, Head) => {
  if (!Allowed(Req)) {
    console.log(`CONNECT ${Req.url} -> 407 (${Req.headers['proxy-authorization'] ? 'mauvais identifiants' : 'sans identifiants'})`);
    Client.end('HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm="test"\r\nContent-Length: 0\r\n\r\n');
    return;
  }
  const [Host, P] = Req.url.split(':');
  const Up = net.connect(Number(P || 443), Host, () => {
    console.log(`CONNECT ${Req.url} -> 200`);
    Client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    Up.write(Head);
    Up.pipe(Client); Client.pipe(Up);
  });
  Up.on('error', E => { console.log(`CONNECT ${Req.url} -> erreur ${E.message}`); Client.end(); });
  Client.on('error', () => Up.destroy());
});

Server.listen(Port, '127.0.0.1', () => console.log(`proxy de test sur 127.0.0.1:${Port}${Auth ? ' (Basic)' : ''}`));
