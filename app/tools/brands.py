"""Makes the letters for well-known sites from the npm packages simple-icons and @phosphor-icons/core, and the table that knows them by address.
usage: brands.py <node_modules> <assets/fonts> <core/src/brands.rs>
Marks belong to their owners; they are here only to say where a link leads."""
import json, os, sys
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.transformPen import TransformPen
from fontTools.svgLib.path import SVGPath

nm, out, rs = sys.argv[1:4]
# kind | name | mark (simple-icons name, or :name for Phosphor, - for none) | addresses, where a longer one wins | * when its real icon has several colours | own colour
SITES = """
Post|X|x|x.com twitter.com fxtwitter.com vxtwitter.com t.co
Post|Threads|threads|threads.net threads.com
Post|Bluesky|bluesky|bsky.app
Post|Mastodon|mastodon|mastodon.social mstdn.jp mastodon.online mas.to
Post|Facebook|facebook|facebook.com fb.com fb.watch fb.me
Post|Instagram|instagram|instagram.com
Post|LinkedIn|:linkedin-logo-fill|linkedin.com lnkd.in||0A66C2
Post|Reddit|reddit|reddit.com redd.it
Post|Pinterest|pinterest|pinterest.com pin.it
Post|Tumblr|:tumblr-logo-fill|tumblr.com||36465D
Post|Quora|quora|quora.com
Post|Hacker News|ycombinator|news.ycombinator.com
Post|Product Hunt|producthunt|producthunt.com
Film|YouTube|youtube|youtube.com youtu.be youtube-nocookie.com
Song|YouTube Music|youtubemusic|music.youtube.com
Film|TikTok|tiktok|tiktok.com
Film|Vimeo|vimeo|vimeo.com
Film|Twitch|twitch|twitch.tv
Film|Dailymotion|dailymotion|dailymotion.com dai.ly
Film|Bilibili|bilibili|bilibili.com b23.tv bilibili.tv
Film|Niconico|niconico|nicovideo.jp nico.ms
Film|Netflix|netflix|netflix.com
Film|Loom|loom|loom.com
Film|TED|ted|ted.com
Song|Spotify|spotify|open.spotify.com spotify.link spotify.com
Song|SoundCloud|soundcloud|soundcloud.com
Song|Apple Music|applemusic|music.apple.com
Song|Bandcamp|bandcamp|bandcamp.com
File|Google Drive|googledrive|drive.google.com|*
Folder|Google Drive|googledrive|drive.google.com/drive|*
Paper|Google Docs|googledocs|docs.google.com/document|*
Sheet|Google Sheets|googlesheets|docs.google.com/spreadsheets sheets.google.com|*
Deck|Google Slides|googleslides|docs.google.com/presentation slides.google.com|*
Form|Google Forms|googleforms|docs.google.com/forms forms.gle forms.google.com|*
Paper|Google Docs|googledocs|docs.google.com|*
Meet|Google Meet|googlemeet|meet.google.com|*
Meet|Google Calendar|googlecalendar|calendar.google.com calendar.app.google|*
Place|Google Maps|googlemaps|maps.google.com maps.app.goo.gl goo.gl/maps google.com/maps google.com.vn/maps|*
Picture|Google Photos|googlephotos|photos.google.com photos.app.goo.gl|*
Page|Gmail|gmail|mail.google.com|*
App|Google Play|googleplay|play.google.com|*
Page|Google Colab|googlecolab|colab.research.google.com
Chat|Gemini|googlegemini|gemini.google.com|*
Page|Google|google|google.com g.co goo.gl google.com.vn google.co.jp|*
File|Dropbox|dropbox|dropbox.com db.tt
File|OneDrive|-|onedrive.live.com 1drv.ms|*|0078D4
File|SharePoint|-|sharepoint.com|*|038387
File|Box|box|box.com
File|MEGA|mega|mega.nz mega.io
File|iCloud|icloud|icloud.com
File|MediaFire|-|mediafire.com|*|1299F3
Paper|Word|:microsoft-word-logo-fill|word.office.com word.cloud.microsoft||2B579A
Sheet|Excel|:microsoft-excel-logo-fill|excel.office.com excel.cloud.microsoft||217346
Deck|PowerPoint|:microsoft-powerpoint-logo-fill|powerpoint.office.com powerpoint.cloud.microsoft||D24726
Paper|Notion|notion|notion.so notion.site notion.com
Paper|Confluence|confluence|atlassian.net/wiki
Paper|Coda|:coda-logo-fill|coda.io||F46A54
Paper|Medium|medium|medium.com
Paper|DEV|devdotto|dev.to
Paper|Substack|substack|substack.com
Paper|Qiita|qiita|qiita.com
Paper|Zenn|zenn|zenn.dev
Paper|Wikipedia|wikipedia|wikipedia.org
Paper|MDN|mdnwebdocs|developer.mozilla.org
Sheet|Airtable|airtable|airtable.com
Task|Linear|linear|linear.app
Task|Trello|trello|trello.com
Task|Jira|jira|atlassian.net atlassian.com/software/jira
Task|Asana|asana|asana.com
Task|ClickUp|clickup|clickup.com
Code|GitHub|github|github.com gist.github.com
Code|GitHub Pages|github|github.io
Code|GitLab|gitlab|gitlab.com
Code|Bitbucket|bitbucket|bitbucket.org
Code|Stack Overflow|stackoverflow|stackoverflow.com
Code|CodePen|:codepen-logo-fill|codepen.io||1E1F26
Code|CodeSandbox|codesandbox|codesandbox.io
Code|StackBlitz|stackblitz|stackblitz.com
Code|Replit|:replit-logo-fill|replit.com||F26207
Code|npm|npm|npmjs.com
Code|crates.io|rust|crates.io docs.rs rust-lang.org lib.rs
Code|PyPI|pypi|pypi.org
Code|Docker|docker|docker.com
Code|Kaggle|kaggle|kaggle.com
Code|Hugging Face|huggingface|huggingface.co hf.co
Code|LeetCode|leetcode|leetcode.com
Code|Laravel|laravel|laravel.com
Code|PHP|php|php.net
Code|Postman|postman|postman.com getpostman.com
Code|Sentry|sentry|sentry.io
Code|Cloudflare|cloudflare|cloudflare.com workers.dev pages.dev
Code|Vercel|vercel|vercel.com vercel.app
Code|Netlify|netlify|netlify.com netlify.app
Code|Supabase|supabase|supabase.com
Code|Firebase|firebase|firebase.google.com web.app firebaseapp.com
Code|Google Cloud|googlecloud|cloud.google.com
Code|AWS|-|aws.amazon.com|*|FF9900
Design|Figma|figma|figma.com|*
Design|Canva|-|canva.com canva.link|*|00C4CC
Design|Miro|miro|miro.com
Design|Excalidraw|excalidraw|excalidraw.com
Design|Framer|:framer-logo-fill|framer.com||0055FF
Picture|Behance|behance|behance.net
Picture|Dribbble|dribbble|dribbble.com
Picture|ArtStation|artstation|artstation.com
Picture|Sketchfab|sketchfab|sketchfab.com
Picture|pixiv|pixiv|pixiv.net
Picture|Unsplash|unsplash|unsplash.com
Picture|Imgur|imgur|imgur.com
Picture|GIPHY|giphy|giphy.com gph.is
Game|Steam|steam|steampowered.com steamcommunity.com s.team
Game|itch.io|itchdotio|itch.io
Game|Epic Games|epicgames|epicgames.com
Game|Godot|godotengine|godotengine.org
Game|Unity|unity|unity.com unity3d.com
Game|Unreal Engine|unrealengine|unrealengine.com
Game|Roblox|roblox|roblox.com
Game|PlayStation|playstation|playstation.com
Game|Nintendo|-|nintendo.com nintendo.co.jp|*|E60012
Chat|Discord|discord|discord.com discord.gg discordapp.com
Chat|Slack|:slack-logo-fill|slack.com|*|4A154B
Chat|Telegram|telegram|t.me telegram.me telegram.org
Chat|WhatsApp|whatsapp|whatsapp.com wa.me
Chat|Messenger|messenger|m.me messenger.com
Chat|Zalo|zalo|zalo.me zaloapp.com
Chat|LINE|line|line.me lin.ee
Chat|Chatwork|-|chatwork.com|*|F03747
Meet|Zoom|zoom|zoom.us zoom.com
Meet|Teams|:microsoft-teams-logo-fill|teams.microsoft.com teams.live.com||5B5FC7
Chat|Claude|claude|claude.ai claude.com claude.site
Chat|ChatGPT|:open-ai-logo-fill|chatgpt.com chat.openai.com openai.com||10A37F
App|App Store|appstore|apps.apple.com
App|Apple|apple|apple.com
Shop|Amazon|:amazon-logo-fill|amazon.com amazon.co.jp amzn.to a.co amzn.asia||FF9900
Shop|Shopee|shopee|shopee.vn shopee.com shope.ee
Shop|Lazada|-|lazada.vn lazada.com|*|0F156D
Shop|Tiki|-|tiki.vn|*|1A94FF
Shop|Patreon|patreon|patreon.com
Shop|Ko-fi|kofi|ko-fi.com
Shop|Gumroad|gumroad|gumroad.com gum.co
"""
si = json.load(open(f"{nm}/simple-icons/data/simple-icons.json")); si = si if isinstance(si, list) else si["icons"]
slug = lambda i: i.get("slug") or i["title"].lower().replace("+", "plus").replace(".", "dot").replace("&", "and").translate({ord(c): None for c in " -'/:!"})
hexes = {slug(i): i["hex"] for i in si}

def light(h):
    f = lambda v: v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4
    r, g, b = (f(int(h[i:i + 2], 16) / 255) for i in (0, 2, 4)); return .2126 * r + .7152 * g + .0722 * b
def mix(h, k, t): return "".join(f"{round(int(h[i:i + 2], 16) * (1 - k) + t * k):02X}" for i in (0, 2, 4))
def on(h, dark):
    """The same colour, but never so close to the ground that the mark is lost."""
    if dark and light(h) < .02: return "F1F1F1"
    for _ in range(40):
        if (light(h) + .05) / .06 >= 5 if dark else 1.05 / (light(h) + .05) >= 1.9: break
        h = mix(h, .06, 255 if dark else 0)
    return h

fb = FontBuilder(1024, isTTF=True); glyphs, cmap, adv, at, rows = {".notdef": TTGlyphPen(None).glyph()}, {}, {".notdef": (1024, 0)}, {}, []
for l in SITES.strip().splitlines():
    kind, name, mark, where, *more = l.split("|"); many = more[:1] == ["*"]; own = more[1] if len(more) > 1 else None
    if mark != "-" and mark not in at:
        p = f"{nm}/@phosphor-icons/core/assets/fill/{mark[1:]}.svg" if mark[0] == ":" else f"{nm}/simple-icons/icons/{mark}.svg"
        svg, b = SVGPath(p), BoundsPen(None); svg.draw(b); x0, y0, x1, y1 = b.bounds; k = 944 / max(x1 - x0, y1 - y0)
        pen = TTGlyphPen(None); SVGPath(p).draw(TransformPen(Cu2QuPen(pen, 1.0, reverse_direction=True), (k, 0, 0, -k, 512 - k * (x0 + x1) / 2, 512 + k * (y0 + y1) / 2)))
        cp = 0xE000 + len(at); at[mark] = cp; g = f"b{cp:x}"; glyphs[g] = pen.glyph(); cmap[cp] = g
    h = own or hexes[mark]
    mark_ = f"'\\u{{{at[mark]:x}}}'" if mark != "-" else "'\\0'"
    rows.append(f'    Brand {{ name: "{name}", kind: Kind::{kind}, mark: {mark_}, ink: 0x{on(h, False).lower()}, night: 0x{on(h, True).lower()}, many: {str(many).lower()}, at: &[{", ".join(chr(34) + w + chr(34) for w in where.split())}] }},')
cmap[ord("m")] = next(iter(cmap.values()))
fb.setupGlyphOrder(list(glyphs)); fb.setupCharacterMap(cmap); fb.setupGlyf(glyphs)
for g in glyphs: adv[g] = (1024, getattr(glyphs[g], "xMin", 0) or 0)
fb.setupHorizontalMetrics(adv); fb.setupHorizontalHeader(ascent=1024, descent=0); fb.setupNameTable({"familyName": "Be Brands", "styleName": "Regular", "fullName": "Be Brands Regular", "psName": "BeBrands-Regular"})
fb.setupOS2(sTypoAscender=1024, sTypoDescender=0, sTypoLineGap=0, usWinAscent=1024, usWinDescent=0); fb.setupPost(keepGlyphNames=False); fb.save(f"{out}/BeBrands.ttf")
open(rs, "w").write("//! Made by tools/brands.py. Marks: Simple Icons (CC0) and Phosphor (MIT); each belongs to its owner.\n\nuse crate::link::{Brand, Kind};\n\npub static BRANDS: &[Brand] = &[\n" + "\n".join(rows) + "\n];\n")
print(len(rows), "sites,", len(at), "marks,", os.path.getsize(f"{out}/BeBrands.ttf"), "bytes")
