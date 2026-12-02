# PDM Command Line Tool

Command line tool for managing UMI power distribution modules.

## Installing

```sh
cargo install umi-pdm-tool --locked
```

## Device support

- PDM20
- PDM36

## Usage

Commands are grouped by device. Each device subcommand takes a CAN bus
interface and a device address:

```sh
pdm-tool <DEVICE> --interface <INTERFACE> [--address <ADDRESS>] <COMMAND>
```

- `--interface` — CAN bus interface (required), e.g. `can0`.
- `--address` — device address. Defaults to `0x50` for PDM20 and `0x55` for
  PDM36. Accepts decimal or `0x`-prefixed hex.

Run `pdm-tool --help`, `pdm-tool pdm20 --help`, or
`pdm-tool pdm36 --help` for the full list of commands.
