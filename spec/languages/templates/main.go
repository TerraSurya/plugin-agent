package main

import (
	"encoding/json"
	"os"
)

type Object = map[string]any

func main() {
	decoder := json.NewDecoder(os.Stdin)
	decoder.UseNumber()
	output := json.NewEncoder(os.Stdout)
	if len(os.Args) != 2 {
		os.Exit(2)
	}
	switch os.Args[1] {
	case "cli":
		os.Stdout.WriteString("starter\n")
	case "hook":
		var event Object
		if decoder.Decode(&event) != nil || event == nil {
			os.Exit(1)
		}
		output.Encode(Object{"continue": true})
	case "mcp":
		for {
			var request Object
			if decoder.Decode(&request) != nil {
				return
			}
			id, ok := request["id"]
			if !ok {
				continue
			}
			response := Object{"jsonrpc": "2.0", "id": id}
			switch request["method"] {
			case "initialize":
				response["result"] = Object{
					"protocolVersion": "2025-03-26",
					"capabilities":    Object{"tools": Object{}},
					"serverInfo":      Object{"name": "starter", "version": "0.1.0"},
				}
			case "ping":
				response["result"] = Object{}
			case "tools/list":
				response["result"] = Object{"tools": []any{}}
			default:
				response["error"] = Object{"code": -32601, "message": "Method not found"}
			}
			if output.Encode(response) != nil {
				os.Exit(1)
			}
		}
	default:
		os.Exit(2)
	}
}
