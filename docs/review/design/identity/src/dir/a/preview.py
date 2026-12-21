#!/usr/bin/env python3
"""A light-mode copy of the page for my own checks (never shown): dir/a/preview-light.html"""
import re
R = "@ROOT@/identity/"
s = open(R + "index.html").read()
i, j = s.index('<section class="block" id="a">'), s.index('<section class="block" id="b">')
sec = s[i:j].replace('data-mode="dark"', 'data-mode="light"').replace('loading="lazy"', "")
sec = re.sub(r'src="img/(\w+)/([\w-]+)-dark\.webp" data-src-dark', r'src="img/\1/\2-light.webp" data-src-dark', sec)
dark = s[i:j].replace('loading="lazy"', "")
for name, body in (("light", sec), ("dark", dark)):
    out = (s[:i] + body + s[j:]).replace('src="img/', 'src="' + R + 'img/').replace('url("fonts/', 'url("' + R + 'fonts/')
    open(__file__.replace("preview.py", f"preview-{name}.html"), "w").write(out)
print("ok")
