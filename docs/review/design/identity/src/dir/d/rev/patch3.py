"""Round 2, direction D: small corrections after reading the rebuilt section. Run once from dir/d."""
from pathlib import Path
HERE = Path(__file__).resolve().parent.parent
def rep(t, old, new, n=1):
    assert t.count(old) >= 1, old[:70]
    return t.replace(old, new, n)

p = HERE / "gp_1.py"; t = p.read_text()
t = rep(t, '("main", "Janela principal: dois agentes, um trabalhando e um esperando permissão; outro esperando por você.")',
           '("main", "Janela principal: três agentes, um pedindo permissão, um trabalhando e um esperando por você.")')
p.write_text(t)

p = HERE / "gp_2.py"; t = p.read_text()
t = rep(t, "<li>Seis cores de estado (azul, roxo, verde, amarelo, laranja, vermelho) → três famílias: neutro, âmbar, vermelho.</li>",
           "<li>Sete cores de estado (verde, azul, roxo, amarelo, laranja, vermelho, cinza) → três famílias: neutro, âmbar, vermelho.</li>\n<li>Amarelo em “modificado” no git → azul, só nos temas Hive.</li>")
t = rep(t, '<div class="col" style="max-width:440px"><p><b>O que olhar.</b></p><ul>', '<div class="col" style="max-width:440px;gap:0"><p style="margin:0"><b>O que olhar.</b></p><ul>')
# the earlier rounds' list of cuts is history: folded, so the section stays readable
a = t.index("<h4>O que esta revisão cortou</h4>")
b = t.index("<h4>O teste “feito por IA”, com as duas metades</h4>")
old = t[a:b]
assert old.count("<ul") == 1 and old.count("</ul>") == 1
new = old.replace("<h4>O que esta revisão cortou</h4>", "<details><summary>O que as quatro rodadas anteriores cortaram (17 itens)</summary>").rstrip("\n") + "</details>\n"
t = t[:a] + new + t[b:]
p.write_text(t)
print("ok")
