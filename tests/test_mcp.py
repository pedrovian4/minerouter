import httpx
import pytest
from mcp import Client

from ont_tui import mcp_server
from ont_tui.client import Router
from test_ont import FakeRouter


@pytest.fixture
def saved(monkeypatch):
    login = ["192.168.18.1", "admin", "s&nh@#ç"]
    monkeypatch.setattr(mcp_server.settings, "load", lambda: tuple(login))
    return login


def server(fake):
    return mcp_server.build(lambda host: Router(host, httpx.MockTransport(fake)))


async def test_tools_block_and_logout(saved):
    fake = FakeRouter()
    async with Client(server(fake)) as client:
        tools = {t.name: t.annotations for t in (await client.list_tools()).tools}
        assert len(tools) == 8
        assert tools["list_devices"].read_only_hint and tools["reboot_router"].destructive_hint
        result = await client.call_tool("list_devices", {})
        assert not result.is_error and "TV da sala" in result.content[0].text
        assert not (await client.call_tool("block_device", {"mac": "AA:BB:CC:00:00:01"})).is_error
        assert "aa:bb:cc:00:00:01" in fake.filter
        unknown = await client.call_tool("block_device", {"mac": "aa:bb:cc:00:00:99"})
        assert unknown.is_error and "list_devices" in unknown.content[0].text
        assert not (await client.call_tool("unblock_device", {"mac": "aa:bb:cc:00:00:01"})).is_error
        assert fake.filter == {} and fake.logins == 1
    assert "logout" in fake.posts[-1][0]


async def test_refused_login_is_tried_once(saved):
    saved[2] = "errada"
    fake = FakeRouter()
    async with Client(server(fake)) as client:
        for _ in range(4):
            assert (await client.call_tool("list_devices", {})).is_error
        assert fake.logins == 1
        saved[2] = "s&nh@#ç"
        assert not (await client.call_tool("list_devices", {})).is_error


async def test_missing_login_explains_what_to_do(saved):
    saved[2] = ""
    async with Client(server(FakeRouter())) as client:
        result = await client.call_tool("connection_status", {})
        assert result.is_error and "ont-tui" in result.content[0].text
