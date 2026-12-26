if $mode == "hook" then
  if type == "object" then {continue:true} else error("expected object") end
elif has("id") then
  {jsonrpc:"2.0",id} + (
    if .method == "initialize" then
      {result:{protocolVersion:"2025-03-26",capabilities:{tools:{}},
               serverInfo:{name:"starter",version:"0.1.0"}}}
    elif .method == "ping" then {result:{}}
    elif .method == "tools/list" then {result:{tools:[]}}
    else {error:{code:-32601,message:"Method not found"}} end
  )
else empty end
