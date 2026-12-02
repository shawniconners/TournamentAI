import http from 'node:http';
import https from 'node:https';
import net from 'node:net';
import dgram from 'node:dgram';
import dns from 'node:dns';
import { syncBuiltinESMExports } from 'node:module';

// These scientific tests may use synthetic in-memory stores, never live services.
const denied = () => { throw new Error('Offline parity harness forbids network access'); };
globalThis.fetch = denied;
http.request = denied as typeof http.request;
http.get = denied as typeof http.get;
https.request = denied as typeof https.request;
https.get = denied as typeof https.get;
net.connect = denied as typeof net.connect;
net.createConnection = denied as typeof net.createConnection;
net.Socket.prototype.connect = denied as typeof net.Socket.prototype.connect;
dgram.createSocket = denied as typeof dgram.createSocket;
dns.lookup = denied as unknown as typeof dns.lookup;
syncBuiltinESMExports();
