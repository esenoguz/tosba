const fs = require('node:fs');
const crypto = require('node:crypto');
const https = require('node:https');
const { TAG, SES_UPDATE_SIGNING_KEY } = process.env;
if (!/^v\d+\.\d+\.\d+$/.test(TAG)) throw Error('Geçersiz etiket');
const version = TAG.slice(1);
const body = fs.readFileSync('Tosba.exe');
const size = body.length;
if (size > 40*1024*1024 || body.readUInt16LE() !== 0x5a4d ||
    body.readUInt32LE(body.readUInt32LE(60)) !== 0x4550 ||
    !body.includes(Buffer.from('TOSBA-WIN-VERSION=' + version + '\0'))) throw Error('EXE veya sürüm hatalı');
const key = crypto.createPrivateKey({key: Buffer.from(SES_UPDATE_SIGNING_KEY.trim(),'base64'), format:'der',type:'pkcs8'});
const digest = crypto.createHash('sha256').update(body).digest('hex');
const data = Buffer.from(['SES-UPDATE-v1',version,size,digest,''].join('\n'));
const signature = crypto.sign(null,data,key);
if (!crypto.verify(null,data,{key:fs.readFileSync('src/update-key.der'),format:'der',type:'spki'},signature))
  throw Error('İmza anahtarı eşleşmedi');
const req = https.request({
  host:'92.6.56.131', servername:'ses.internal', path:'/updates/publish', method:'POST',
  ca: new crypto.X509Certificate(fs.readFileSync('src/server.der')).toString(),
  headers:{Host:'ses.internal','Content-Length':size,'X-SES-Version':version,
    'X-SES-SHA256':digest,'X-SES-Signature':signature.toString('base64')}
}, res=>{
  res.resume();
  if(res.statusCode !== 200) throw Error('HTTP ' + res.statusCode);
  console.log('Tosba ' + version + ' SHA-256 ' + digest);
});
req.setTimeout(120000,()=>req.destroy(Error('Zaman aşımı')));
req.end(body);
