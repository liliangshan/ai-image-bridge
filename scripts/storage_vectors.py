"""Generate synthetic provider vectors offline, without importing the Rust signers."""
import hashlib, hmac, json
from urllib.parse import urlencode

STAMP = '20231114T221320Z'
HOSTS = {'aws':'photos.s3.us-east-1.amazonaws.com',
         'virtual-hosted':'photos.store.invalid:9443','path-style':'store.invalid:9443',
         'cos':'photos-1234567890.cos.ap-guangzhou.myqcloud.com',
         'oss':'photos.oss-cn-hangzhou.aliyuncs.com'}


def signature(style, method):
    host = HOSTS[style]
    if style == 'cos':
        period = '1700000000;1700000600'
        request = f'{method.lower()}\n/img/a.png\n\nhost={host}\n'
        digest = hashlib.sha1(request.encode()).hexdigest()
        key = hmac.new(b'synthetic', period.encode(), 'sha1').hexdigest().encode()
        return hmac.new(key, f'sha1\n{period}\n{digest}\n'.encode(), 'sha1').hexdigest()
    oss = style == 'oss'
    scope = '20231114/' + ('cn-hangzhou/oss/aliyun_v4_request' if oss else 'us-east-1/s3/aws4_request')
    algorithm = ('OSS4' if oss else 'AWS4') + '-HMAC-SHA256'
    prefix = 'x-oss-' if oss else 'X-Amz-'
    fields = {'credential':'fixture/'+scope,'date':STAMP,'expires':'600','signature-version':algorithm} if oss else {
        'Algorithm':algorithm,'Credential':'fixture/'+scope,'Date':STAMP,'Expires':'600','SignedHeaders':'host'}
    query = urlencode(sorted((prefix+k,v) for k,v in fields.items()))
    path = ('/photos' if style in ('path-style','oss') else '')+'/img/a.png'
    headers = ('content-type:image/png\n' if method=='PUT' else '') if oss else f'host:{host}\n'
    canonical = '\n'.join([method,path,query,headers,'' if oss else 'host','UNSIGNED-PAYLOAD'])
    message = '\n'.join([algorithm,STAMP,scope,hashlib.sha256(canonical.encode()).hexdigest()])
    key = b'aliyun_v4synthetic' if oss else b'AWS4synthetic'
    for part in scope.split('/'):
        key = hmac.digest(key, part.encode(), 'sha256')
    return hmac.new(key, message.encode(), 'sha256').hexdigest()


if __name__ == '__main__':
    print(json.dumps({s:{m:signature(s,m) for m in ('PUT','HEAD','GET','DELETE')} for s in HOSTS},indent=2))
