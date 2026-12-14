#!/usr/bin/env python3
"""Разовая проверка: есть ли в каталоге Яндекс Музыки другая (оригинальная) версия у треков, которые
сообщество отметило как зацензуренные или удалённые. Только метаданные каталога, без звука и без входа.

usage: check.py sample.json > result.json
Для каждого id: сам трек (доступен ли, пометка «E», версия), затем поиск «исполнитель + название» —
другие версии с тем же исполнителем и названием: доступны ли, есть ли у них пометка «E».
"""
import json, re, sys, time, urllib.parse, urllib.request

API = 'https://api.music.yandex.net'
H = {'User-Agent': 'Yandex-Music-API', 'X-Yandex-Music-Client': 'YandexMusicAndroid/24023621', 'Accept-Language': 'ru'}


def get(path, data=None):
    for attempt in range(4):
        try:
            req = urllib.request.Request(API + path, data=urllib.parse.urlencode(data).encode() if data else None, headers=H)
            with urllib.request.urlopen(req, timeout=25) as r:
                return json.loads(r.read().decode())
        except Exception as e:  # noqa: BLE001
            err = str(e)
            time.sleep(1.5 * (attempt + 1))
    return {'error': err}


def norm(s):
    s = (s or '').lower().replace('ё', 'е')
    s = re.sub(r'\(.*?\)|\[.*?\]', ' ', s)
    s = re.sub(r'\b(explicit|clean|censored|uncensored|edit|version|prod\.?.*)\b', ' ', s)
    return re.sub(r'[^\w]+', ' ', s).strip()


def info(t):
    return {
        'id': str(t.get('id')), 'title': t.get('title'), 'version': t.get('version'),
        'artists': [a.get('name') for a in t.get('artists') or []],
        'available': t.get('available'), 'cw': t.get('contentWarning'),
        'albums': [{'id': a.get('id'), 'title': a.get('title'), 'year': a.get('year'), 'cw': a.get('contentWarning'), 'version': a.get('version')} for a in (t.get('albums') or [])[:3]],
        'dur': t.get('durationMs'),
    }


def main():
    ids = json.load(open(sys.argv[1]))
    tracks = {}
    for i in range(0, len(ids), 50):
        r = get('/tracks', {'track-ids': ','.join(ids[i:i + 50]), 'with-positions': 'false'})
        if 'error' in r:
            print('tracks error', r['error'], file=sys.stderr); continue
        for t in r.get('result') or []:
            tracks[str(t.get('id'))] = info(t)
    rows = []
    for tid in ids:
        t = tracks.get(tid)
        if not t:
            rows.append({'id': tid, 'missing': True}); continue
        q = ' '.join((t['artists'] or [])[:1] + [t['title'] or ''])
        r = get('/search?' + urllib.parse.urlencode({'text': q, 'type': 'track', 'page': 0, 'nocorrect': 'true'}))
        found = []
        res = ((r.get('result') or {}).get('tracks') or {}).get('results') or [] if isinstance(r, dict) else []
        for c in res:
            ci = info(c)
            if ci['id'] == tid: continue
            if norm(ci['title']) != norm(t['title']): continue
            if not set(map(str.lower, ci['artists'])) & set(map(str.lower, t['artists'])): continue
            found.append(ci)
        rows.append({'id': tid, 'track': t, 'search_error': r.get('error') if isinstance(r, dict) else None, 'others': found})
        time.sleep(0.25)
    # сводка
    S = {'sample': len(ids), 'got_meta': len(tracks), 'available': 0, 'unavailable': 0,
         'avail_with_other_version': 0, 'avail_with_other_explicit': 0,
         'unavail_with_available_copy': 0, 'unavail_with_available_explicit_copy': 0, 'search_errors': 0}
    for row in rows:
        t = row.get('track')
        if not t: continue
        if row.get('search_error'): S['search_errors'] += 1
        oth = [o for o in row['others'] if o['available']]
        exp = [o for o in oth if o['cw'] == 'explicit']
        if t['available']:
            S['available'] += 1
            if oth: S['avail_with_other_version'] += 1
            if exp and t['cw'] != 'explicit': S['avail_with_other_explicit'] += 1
        else:
            S['unavailable'] += 1
            if oth: S['unavail_with_available_copy'] += 1
            if exp: S['unavail_with_available_explicit_copy'] += 1
    json.dump({'summary': S, 'rows': rows}, sys.stdout, ensure_ascii=False, indent=1)


if __name__ == '__main__':
    main()
