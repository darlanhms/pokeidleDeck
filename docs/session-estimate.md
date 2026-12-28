# Estimativa de metas de sessão

O exemplo Rust calcula o tempo necessário para atingir uma meta de XP ou ouro a partir do valor atual e da taxa por hora informada manualmente.

Na pasta `src-tauri`, execute

```sh
cargo run --example session_estimate -- 100 400 200
cargo test --example session_estimate
```

O primeiro comando estima 1 h e 30 min. Os argumentos são valor atual, meta e taxa por hora. Use ponto para decimais. A estimativa arredonda para cima em minutos e pressupõe uma taxa constante. Se a meta já foi atingida, retorna zero. Valores negativos, não finitos e taxa zero para uma meta pendente são recusados.

O exemplo é executado separadamente da interface e não acessa contas nem serviços de rede.
