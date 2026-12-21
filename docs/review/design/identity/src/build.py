#!/usr/bin/env python3
"""Assembles identity/index.html from parts/*.html (every intermediate version renders)."""
import re, sys, time
from pathlib import Path

SRC = Path(__file__).resolve().parent
OUT = SRC.parent / "identity" / "index.html"
SECTIONS = [
    ("resumo", "Resumo", "00-summary.html", "", "Em uma página", "wrap"),
    ("diagnostico", "Diagnóstico", "10-diagnosis.html", "1", "O que hoje é Zed, o que é genérico, e onde há espaço", "wrap"),
    ("principios", "Princípios", "20-principles.html", "2", "De onde a identidade sai", "wrap"),
    ("logo", "Logo", "30-logo.html", "3", "A marca, o ícone do app e o ícone da barra de menus", "wide"),
    ("direcoes", "As três direções", "40-briefs.html", "4", "Três identidades, lado a lado", "wide"),
    ("a", "Direção A", "50-dir-a.html", "4A", "Direção A", "wide"),
    ("b", "Direção B", "60-dir-b.html", "4B", "Direção B", "wide"),
    ("d", "Direção D", "75-dir-d.html", "4D", "Direção D", "wide"),
    ("comparar", "Comparação", "80-compare.html", "5", "Comparação e recomendação", "wide"),
    ("r", "Recomendada", "r", "6", "A recomendada: a Moderna com os estados aprovados e as abas do Favo", "wide"),
    ("perguntas", "Perguntas", "90-questions.html", "7", "O que você precisa decidir", "wrap"),
]

# The director's corrections to the directions' parts, applied at build time so a regenerated part keeps them.
# The pass names are TODO.md's: 33.7 holds Settings; 33.8 is the flows and 33.9 words, accessibility and feel.
FIXES = {
 "50-dir-a.html": [
  ("<td class='n'>33.8</td><td><b>Ajustes</b></td>", "<td class='n'>33.7</td><td><b>Ajustes</b> (a mesma passada dos diálogos)</td>"),
  ("<td class='n'>33.9</td><td><b>Temas</b></td>", "<td class='n'>33.3</td><td><b>Temas</b> (entram primeiro, junto com a moldura)</td>"),
  ("Um ponto a menos que a primeira versão: os 14 ícones próprios saíram.", "Um ponto a menos que a primeira versão: os 14 ícones próprios saíram. As passadas 33.8 (os fluxos) e 33.9 (palavras, acessibilidade e sensação) não ganham trabalho próprio desta direção: só conferem."),
 ],
 "60-dir-b.html": [
  ("<td><b>33.8</b></td><td>Configurações</td>", "<td><b>33.7</b></td><td>Configurações (o mesmo passe dos diálogos)</td>"),
  ("<td><b>33.9</b></td><td>Temas, palavras e acessibilidade</td>", "<td><b>33.9</b></td><td>Palavras, acessibilidade e os arquivos de tema</td>"),
  ("Os nomes dos passes seguem a lista comum às direções; no <code>TODO.md</code>, o 33.8 é o passe dos fluxos e o 33.9 o de palavras e acessibilidade. O trabalho de tema cabe neles sem mudar as reservas.", "O passe 33.8 (os fluxos) não ganha trabalho próprio desta direção: só confere. As reservas de pontos do <code>TODO.md</code> não mudam."),
 ],
}
# Section 6 is long: in each piece's part, what the closing tables of the section already sum up (what it
# moves, its cost, what was not verified) opens on a click, and so do the proofs of the approved states and
# direction D's pictures under other themes.  (start, end or None for the part's end, the summary's text)
TAIL = "Desta peça: o que muda, o custo e o que não foi verificado (abrir)"
FOLDS = {
    "10-states.html": [("<h4>As provas", "<h4>O que muda", "As provas e o resto do desenho: 14 e 11 px, cinco superfícies, sem cor, daltonismo, o que testei e tirei, movimento (abrir)"),
                       ("<h4>O que muda", None, TAIL)],
    "20-k1.html": [("<h4>O que muda", None, TAIL)],
    "30-k2.html": [("<h4>O que muda", None, TAIL)],
    "40-type.html": [("<h4>O que muda", None, TAIL)],
    "50-themes.html": [("<h4>A direção D: as mesmas duas provas", "<h4>O que é fixo", "A direção D sob os mesmos temas, e o que quebrou na captura (abrir)"),
                       ("<h4>O que muda", None, TAIL)],
}
# The director's corrections to a fork's part of section 6, applied when the page is built (the part's file stays
# its author's): the side panel and Settings lost their ear (the human, 2026-12-20: "a tab only where there are tabs").
RFIXES = {
    "20-k1.html": [
        (" O painel lateral ganha a mesma orelha, com o nome do que ele mostra.", " O painel lateral não ganha orelha: ele não é uma aba, e tem um título com o X de fechar, como hoje (veja <a href=\"#r-formas\">“Uma aba só onde há abas”</a>)."),
        (" O painel de terminais e o painel lateral, cada um com a sua orelha.", " O painel de terminais, com a orelha da aba ativa, e o painel lateral, com um título."),
        ("o conteúdo fica no painel, com a orelha “Settings”.", "o conteúdo fica no painel, com o título “Settings” no topo dele."),
        ("a aba ativa vira orelha do painel e o painel lateral ganha orelha;", "a aba ativa vira orelha do painel;"),
        ("orelha do painel lateral, ", ""),
        # the tooltip joined the menus' family when the toast was redesigned (fork OV)
        ("Aqui a dica traz a tecla ou o fato, e tem a cor da moldura porque é o Hive falando.", "Aqui a dica traz a tecla ou o fato, e é um menu pequeno: a mesma superfície e o mesmo fio dos menus."),
    ],
}
def fold(name, t):
    for old, new in RFIXES.get(name, []):
        if old in t: t = t.replace(old, new)
        else: print(f"  fix not applied in {name}: {old[:60]}")
    for start, end, text in FOLDS.get(name, []):
        if t.count(start) != 1 or (end and t.count(end) != 1): print(f"  fold not applied in {name}: {start}"); continue
        i = t.index(start); j = t.index(end) if end else len(t)
        body, rest = t[i:j], t[j:]
        k = body.count("</div>") - len(re.findall(r"<div\b", body))   # closers of the part's own wrappers
        while k > 0 and body.rstrip().endswith("</div>"):
            body = body.rstrip()[:-6]; rest = "</div>\n" + rest; k -= 1
        if k != 0 or body.count("<details") != body.count("</details>"): print(f"  fold not applied in {name} (unbalanced): {start}"); continue
        t = t[:i] + f'<details class="more"><summary>{text}</summary>\n' + body + "\n</details>\n" + rest
    return t

def part(name):
    p = SRC / "parts" / name
    if p.is_dir():   # a section written by several people: its files in name order
        ts = [fold(f.name, f.read_text()) for f in sorted(p.glob("*.html"))]
        if not ts: return None, "wip"
        sts = [(re.match(r"\s*<!--\s*status:\s*(\w+)\s*-->", x) or [0, "ok"])[1] for x in ts]
        return "\n".join(ts), ("ok" if all(s == "ok" for s in sts) else "wip")
    if not p.exists():
        return None, "wip"
    t = p.read_text()
    for old, new in FIXES.get(name, []):
        if old in t: t = t.replace(old, new)
        elif new not in t: print(f"  fix not applied in {name}: {old[:60]}")
    m = re.match(r"\s*<!--\s*status:\s*(\w+)\s*-->", t)
    return t, (m.group(1) if m else "ok")

def chip(st):
    return '<span class="chip ok">pronto</span>' if st == "ok" else '<span class="chip wip">em preparação…</span>'

SHORT = {
    "a": ('<div id="a-s3">', "<b>Referência.</b> Você gostou do Favo. Dele, a recomendada (seção 6) leva o estilo das abas e a letra. Os ícones de estado do Favo ficaram como alternativa, fechada, na seção 6."),
    "b": ("<h3>Tema</h3>", "<b>Referência.</b> Nenhuma peça da B entrou na recomendada (seção 6). A fileira de estados no alto da janela é a primeira que eu testaria depois, no app de verdade."),
    "d": ('<div id="d-s3">', "<b>Referência.</b> A Moderna é a base da recomendada (seção 6). Você disse que ela é “moderna, mas genérica”; a seção 6 é a resposta a isso. As abas em pílula, que você não preferiu, ficam só aqui."),
}
OPEN_JS = """
// a link to something inside a closed <details> opens it first
(function(){function openFor(id){var el=id&&document.getElementById(id);var hit=false;while(el){if(el.tagName==='DETAILS'&&!el.open){el.open=true;hit=true}el=el.parentElement}return hit}
function go(){var id=decodeURIComponent(location.hash.slice(1));if(openFor(id)){var el=document.getElementById(id);if(el)el.scrollIntoView()}}
addEventListener('hashchange',go);if(location.hash)go();})();
"""

def main():
    css = (SRC / "base.css").read_text()
    js = (SRC / "base.js").read_text() + OPEN_JS
    extra_css = "".join(p.read_text() for p in sorted((SRC / "css").glob("*.css"))) if (SRC / "css").exists() else ""
    nav, prog, body = [], [], []
    for sid, short, fname, num, title, width in SECTIONS:
        html, st = part(fname)
        nav.append(f'<a href="#{sid}">{short}</a>')
        if sid != "resumo":
            prog.append(f'<li><a href="#{sid}">{num} · {short}<small>{chip(st)}</small></a></li>')
        if html is None:
            html = f'<header><span class="num">{num}</span><h2>{title}</h2></header><p class="pending">em preparação…</p>'
        # the director's additions to a direction's section go right after its header
        extra = SRC / "parts" / f"{fname[:2]}-insert.html"
        if extra.exists() and "</header>" in html:
            html = html.replace("</header>", "</header>" + extra.read_text(), 1)
        if sid in SHORT and SHORT[sid][0] in html:
            # A, B and D stay as reference (the human, 2026-12-20): the head and the screens show, the rest opens on a click
            mark, note = SHORT[sid]; cut = html.index(mark)
            html = (html[:cut] + f'<div class="note ref"><p>{note}</p></div><details class="more"><summary>Ver a direção inteira: tema, letra, estados, movimento, componentes, custo e riscos</summary>'
                    + html[cut:] + "</details>")
        body.append(f'<section class="block" id="{sid}"><div class="{width}">{html}</div></section>')
    now = time.strftime("%d/%m/%Y, %H:%M")
    doc = f"""<!DOCTYPE html>
<html lang="pt-BR" data-page="light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Hive — identidade visual (33.2)</title>
<style>{css}{extra_css}</style>
</head>
<body>
<div class="top"><div class="wide">
  <a class="brand" href="#topo">Hive · identidade visual</a>
  <nav aria-label="Seções">{''.join(nav)}</nav>
  <button class="pg" type="button" title="Alterna o tema desta página (não o do Hive)">Página clara / escura</button>
</div></div>
<header class="hero" id="topo"><div class="wrap">
  <p class="eyebrow">Etapa 33 · tarefa 33.2 · proposta para você escolher</p>
  <h1>Hive com uma cara <em>só dele</em></h1>
  <p class="lede">Hoje o Hive é um parente do Zed com componentes de prateleira. Esta página mostra o porquê, propõe os princípios, uma marca nova e três identidades diferentes para você escolher. Nada aqui mexe no código do produto.</p>
  <div class="meta"><span>Atualizado em {now} (-03)</span><span>A página é refeita a cada parte pronta: recarregue para ver.</span><span>Clique numa imagem para ampliar.</span></div>
  <ul class="progress">{''.join(prog)}</ul>
</div></header>
<main>
{''.join(body)}
</main>
<footer class="wrap" style="padding:60px 28px 90px;color:var(--ink-3);font-size:13px">
  <p>Marcas de terceiros citadas (Zed, Linear, Raycast e outras) pertencem aos seus donos e aparecem só como referência de análise. A checagem de semelhança dos logos não é uma liberação jurídica.</p>
</footer>
<div class="lightbox" role="dialog" aria-label="Imagem ampliada"><img alt=""><div class="cap"></div></div>
<script>{js}</script>
</body>
</html>"""
    tmp = OUT.with_suffix(f".{__import__('os').getpid()}.tmp"); tmp.write_text(doc); __import__("os").replace(tmp, OUT)
    print(f"wrote {OUT} ({len(doc)//1024} KB)")

if __name__ == "__main__":
    main()
