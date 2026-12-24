# Segurança

## Uso responsável

O minerouter tem capacidade de interferir em redes (bloquear dispositivos, reiniciar
roteador, MITM, força bruta, deauth). Use **somente em redes que você tem autorização para
testar**. Varredura e interferência em rede de terceiros sem autorização é crime.

## Reportando vulnerabilidade

Se encontrar uma falha de segurança no minerouter (não na rede que ele testa), não abra uma
issue pública. Envie os detalhes em privado para o mantenedor (veja o dono do repositório).
Vamos responder o quanto antes e creditar você no changelog.

## Modelo

- Senhas ficam no chaveiro do sistema, nunca no repositório.
- O servidor remoto (`minerouter remote`) exige token (`Authorization: Bearer`) e deve rodar
  atrás de um túnel (Tailscale/WireGuard), nunca com porta exposta na internet.
- Capturas, hashes e wordlists geradas vão para diretórios ignorados pelo `.gitignore`.
