export function repeatStep(state,event) {
  const idle = {phase:"idle", completed:0, deadline:0, a:0,b:0,count:1,gapMs:0};
  const result=(state,actions=[])=>({state,actions});
  if(event.type==="reset") return result(idle);
  if(event.type==="start"){
    const {a,b,count,gapMs}=event;
    if(!Number.isFinite(a)||!Number.isFinite(b)||a<0||b-a<0.05||!(count===Infinity||(Number.isInteger(count)&&count>=1))||!Number.isFinite(gapMs)||gapMs<0)return result(idle);
    return result({phase:"playing",completed:0,deadline:0,a,b,count,gapMs},[{type:"seek",time:a},{type:"play"}]);
  }
  if(event.type==="stop")return result(idle,[{type:"pause"}]);
  if(event.type!=="tick")return result(state);
  if(state.phase==="waiting"){
    if(event.now<state.deadline)return result(state);
    return result({...state,phase:"playing",deadline:0},[{type:"seek",time:state.a},{type:"play"}]);
  }
  if(state.phase!=="playing"||event.seeking||(!event.ended&&event.paused)||event.position<state.b-(event.ended?0.025:0))return result(state);
  const completed=state.completed+1;
  if(completed>=state.count)return result({...state,phase:"finished",completed},[{type:"pause"},{type:"seek",time:state.b}]);
  if(state.gapMs>0)return result({...state,phase:"waiting",completed,deadline:event.now+state.gapMs},[{type:"pause"},{type:"seek",time:state.b}]);
  return result({...state,completed},[{type:"seek",time:state.a},{type:"play"}]);
}
