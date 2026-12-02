import os
import asyncio, json, sys, importlib.metadata
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
async def main():
    command, workspace, namespace = sys.argv[1:4]
    results=[]
    for flags in ([], ['--operate','--artifacts']):
        async with stdio_client(StdioServerParameters(command=command,args=['--workspace',workspace,'--instance',namespace,*flags])) as (read,write):
            async with ClientSession(read,write) as session:
                info=await session.initialize()
                tools=await session.list_tools()
                assert len(tools.tools)==(int(os.environ.get('TOURNAMENTAI_EXPECT_OPERATE_TOOLS','10')) if flags else int(os.environ.get('TOURNAMENTAI_EXPECT_OBSERVE_TOOLS','5')))
                result=await session.call_tool('tournamentai_runtime_status',{})
                r=result.model_dump(by_alias=True,mode='json')
                assert not r.get('isError'),r
                value=r.get('structuredContent') or json.loads(r['content'][0]['text'])
                assert value['data']['connected']
                datasets=await session.call_tool('tournamentai_datasets_list',{'workspaceId':value['workspaceId'],'limit':1})
                d=datasets.model_dump(by_alias=True,mode='json')
                assert not d.get('isError'),d
                results.append({'protocol':info.protocol_version,'tools':len(tools.tools),'workspaceId':value['workspaceId'],'runtimeInstanceId':value['runtimeInstanceId']})
    print(json.dumps({'client':'official Python SDK','version':importlib.metadata.version('mcp'),'connections':results,'passed':True}))
asyncio.run(main())
